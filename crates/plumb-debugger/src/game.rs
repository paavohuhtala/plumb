//! Addresses and data layouts in the Ultimate Collection executable (`Sims2EP9.exe` and the
//! Sims2RPC build, which differs only in a header flag).

use std::fmt;

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const IMAGE_BASE: usize = 0x0040_0000;

/// The thread's step function: runs one node of the top frame.
/// `thiscall(thread, frame, 0) -> 0 node done | 1 yielded | 2 invalid primitive result`.
pub const STEP_THREAD: usize = 0x0092_c000;
const STEP_THREAD_PROLOGUE: [u8; 24] = [
    0x64, 0xa1, 0x00, 0x00, 0x00, 0x00, // mov eax, fs:[0]
    0x6a, 0xff, // push -1
    0x68, 0xd0, 0x29, 0x17, 0x01, // push SEH handler
    0x50, // push eax
    0x64, 0x89, 0x25, 0x00, 0x00, 0x00, 0x00, // mov fs:[0], esp
    0x83, 0xec, 0x44, // sub esp, 0x44
];

/// `_ThrowInfo` of every VM error: a C++ `throw` of the error code.
pub const VM_ERROR_THROW_INFO: usize = 0x012f_ef80;
const VM_ERROR_THROW_INFO_BYTES: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x78, 0xef, 0x2f, 0x01];

pub fn check_executable() -> Result<(), String> {
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    if base != IMAGE_BASE {
        return Err(format!("image base {base:#x}, expected {IMAGE_BASE:#x}"));
    }
    expect_bytes("step function", STEP_THREAD, &STEP_THREAD_PROLOGUE)?;
    expect_bytes("VM error throw info", VM_ERROR_THROW_INFO, &VM_ERROR_THROW_INFO_BYTES)
}

pub(crate) fn expect_bytes(what: &str, address: usize, expected: &[u8]) -> Result<(), String> {
    let mut actual = vec![0u8; expected.len()];
    if !read_bytes(address, &mut actual) || actual != expected {
        return Err(format!(
            "{what} at {address:#x} doesn't match (not the UC executable, or already patched)"
        ));
    }
    Ok(())
}

/// Reads memory without faulting on a bad address.
pub fn read_bytes(address: usize, out: &mut [u8]) -> bool {
    let mut read = 0;
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address as _,
            out.as_mut_ptr().cast(),
            out.len(),
            &mut read,
        )
    };
    ok != 0 && read == out.len()
}

fn read_u32(address: usize) -> Option<u32> {
    let mut bytes = [0; 4];
    read_bytes(address, &mut bytes).then(|| u32::from_le_bytes(bytes))
}

fn read_u16(address: usize) -> Option<u16> {
    let mut bytes = [0; 2];
    read_bytes(address, &mut bytes).then(|| u16::from_le_bytes(bytes))
}

fn read_u8(address: usize) -> Option<u8> {
    let mut bytes = [0; 1];
    read_bytes(address, &mut bytes).then(|| bytes[0])
}

/// Number of frames on a thread: its frame-pointer vector at +0x1C (begin) and +0x20 (end).
pub fn thread_depth(thread: usize) -> Option<u32> {
    let begin = read_u32(thread + 0x1c)?;
    let end = read_u32(thread + 0x20)?;
    (end >= begin).then(|| (end - begin) / 4)
}

/// The top frame of a thread. The vector holds frame pointers (a frame's slot 0xA4 returns itself).
pub fn thread_top_frame(thread: usize) -> Option<usize> {
    let end = read_u32(thread + 0x20)?;
    let begin = read_u32(thread + 0x1c)?;
    (end > begin).then_some(())?;
    read_u32(end as usize - 4).map(|frame| frame as usize)
}

pub struct Frame {
    pub tree: u16,
    pub tree_flag: bool,
    pub node: u16,
    pub stack_object: u16,
    pub state: u32,
    pub objects: [u16; 3],
    pub tree_table: u32,
    pub params: Vec<u16>,
    pub locals: Vec<u16>,
}

impl Frame {
    pub fn read(frame: usize) -> Option<Frame> {
        let tree = read_u16(frame + 0x08)?;
        Some(Frame {
            tree: tree & 0x7fff,
            tree_flag: tree & 0x8000 != 0,
            node: read_u16(frame + 0x0c)?,
            stack_object: read_u16(frame + 0x0a)?,
            state: read_u32(frame + 0x10)?,
            objects: [
                read_u16(frame + 0x18)?,
                read_u16(frame + 0x1a)?,
                read_u16(frame + 0x1c)?,
            ],
            tree_table: read_u32(frame + 0x20)?,
            params: read_words(frame + 0x24, read_u8(frame + 0x15)?)?,
            locals: read_words(frame + 0x30, read_u8(frame + 0x14)?)?,
        })
    }
}

/// A `vector<u16>` (begin, end, capacity), at most `count` values.
fn read_words(vector: usize, count: u8) -> Option<Vec<u16>> {
    let begin = read_u32(vector)? as usize;
    let end = read_u32(vector + 4)? as usize;
    let length = (end.saturating_sub(begin) / 2).min(count as usize);
    (0..length).map(|i| read_u16(begin + 2 * i)).collect()
}

impl fmt::Display for Frame {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "tree {:#06x}{} node {} state {:#x} stack_obj {} objs {:?} table {:#x} params {:?} locals {:?}",
            self.tree,
            if self.tree_flag { "*" } else { "" },
            self.node,
            self.state,
            self.stack_object,
            self.objects,
            self.tree_table,
            self.params.iter().map(|&v| v as i16).collect::<Vec<_>>(),
            self.locals.iter().map(|&v| v as i16).collect::<Vec<_>>(),
        )
    }
}

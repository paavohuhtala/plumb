//! Addresses and data layouts in the Ultimate Collection executable (`Sims2EP9.exe` and the
//! Sims2RPC build, which differs only in a header flag).

use std::fmt;

pub use crate::snapshot::Frame;
use crate::snapshot::{self, Memory};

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

/// The game state machine, cached: `cdecl() -> manager`. Slot 0x14 returns the current state ID.
pub const GAME_MANAGER: usize = 0x0079_9b65;
const GAME_MANAGER_BYTES: [u8; 8] = [0xa1, 0xc0, 0x90, 0x48, 0x01, 0x85, 0xc0, 0x75];
/// Where [`GAME_MANAGER`] caches the state machine (its `mov eax, [0x014890C0]`).
const GAME_MANAGER_CACHE: usize = 0x0148_90c0;
pub const GAME_STATE: usize = 0x14;

/// Checks that this is the executable the plugin's addresses are for: the image base and the
/// state machine, which everything uses. Each patch and hook checks its own sites too.
pub fn check_executable() -> Result<(), String> {
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    if base != IMAGE_BASE {
        return Err(format!("image base {base:#x}, expected {IMAGE_BASE:#x}"));
    }
    expect_bytes("game manager", GAME_MANAGER, &GAME_MANAGER_BYTES)
}

/// Checks the VM sites the debugger hooks.
pub fn check_vm() -> Result<(), String> {
    expect_bytes("step function", STEP_THREAD, &STEP_THREAD_PROLOGUE)?;
    expect_bytes("VM error throw info", VM_ERROR_THROW_INFO, &VM_ERROR_THROW_INFO_BYTES)
}

/// The current game state ID, without creating the state machine when it doesn't exist yet.
/// Main thread.
pub fn state_if_created() -> Option<u32> {
    type Method0 = unsafe extern "thiscall" fn(usize) -> usize;
    unsafe {
        let manager = *(GAME_MANAGER_CACHE as *const usize);
        if manager == 0 {
            return None;
        }
        let vtable = *(manager as *const usize);
        let get: Method0 = std::mem::transmute(*((vtable + GAME_STATE) as *const usize));
        Some(get(manager) as u32)
    }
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

/// Number of frames on a thread: its frame-pointer vector at +0x1C (begin) and +0x20 (end).
pub fn thread_depth(thread: usize) -> Option<u32> {
    snapshot::depth(&ProcessMemory, thread as u32)
}

/// The tree ID (without the flag bit) and node of a frame the step function was just called with.
/// The step function reads the frame itself, so the pointer is good for the call; this does the
/// two reads without a system call.
pub fn frame_position(frame: usize) -> Option<(u16, u16)> {
    if frame == 0 {
        return None;
    }
    // SAFETY: see above.
    unsafe {
        let tree = ((frame + 0x08) as *const u16).read_unaligned();
        let node = ((frame + 0x0c) as *const u16).read_unaligned();
        Some((tree & 0x7fff, node))
    }
}

/// Number of frames on a thread the step function was just called with, read without a system
/// call, as [`thread_depth`] reads it.
pub fn step_depth(thread: usize) -> u32 {
    // SAFETY: the step function reads the thread's frame vector itself.
    let (begin, end) = unsafe {
        (
            ((thread + 0x1c) as *const u32).read_unaligned(),
            ((thread + 0x20) as *const u32).read_unaligned(),
        )
    };
    end.saturating_sub(begin) / 4
}

/// The thread's last result byte (inferred: the boolean a node left), after a step that finished.
pub fn thread_last_result(thread: usize) -> Option<bool> {
    // SAFETY: the step function has just run on this thread.
    let byte = unsafe { ((thread + THREAD_LAST_RESULT) as *const u8).read() };
    (byte <= 1).then_some(byte == 1)
}

/// The top frame of a thread. The vector holds frame pointers (a frame's slot 0xA4 returns itself).
pub fn thread_top_frame(thread: usize) -> Option<usize> {
    snapshot::top_frame(&ProcessMemory, thread as u32).map(|frame| frame as usize)
}

impl Frame {
    pub fn read(frame: usize) -> Option<Frame> {
        snapshot::read_frame(&ProcessMemory, frame as u32)
    }
}

const THREAD_LAST_RESULT: usize = 0x2c;

/// `vt_TreeTable`, the vtable of the tree tables the frames hold.
const TREE_TABLE_VTABLE: u32 = 0x0122_36a8;
/// The tree table's slot that returns the GUID of the object definition it belongs to.
const TREE_TABLE_OWNER_GUID: u32 = 0x98;

/// The game's memory, read without faulting.
pub struct ProcessMemory;

impl Memory for ProcessMemory {
    fn read(&self, address: u32, out: &mut [u8]) -> bool {
        read_bytes(address as usize, out)
    }

    /// Calls the tree table's owner getter, but only on an object whose vtable is the tree
    /// table's: the pointer comes from a frame the thread may have left half-built.
    fn owner_guid(&self, table: u32) -> Option<u32> {
        type Method0 = unsafe extern "thiscall" fn(usize) -> u32;
        if table == 0 || self.u32(table)? != TREE_TABLE_VTABLE {
            return None;
        }
        let getter = self.u32(TREE_TABLE_VTABLE + TREE_TABLE_OWNER_GUID)?;
        // SAFETY: the object has the tree table's vtable, whose slot the getter was read from.
        Some(unsafe { std::mem::transmute::<usize, Method0>(getter as usize)(table as usize) })
    }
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

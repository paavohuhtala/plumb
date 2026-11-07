//! `PLUMB_PATCH_ALLOC`: the game allocator replaced by mimalloc. On unless set to `off` or `0`.
//!
//! The game allocates through one allocator object (`0x14786D0`) whose methods are thunks,
//! `jmp [slot]`, into SecuROM-virtualized code: allocate `(size, flags)` at `0x41A02D`, free at
//! `0x4194D3`, aligned allocate `(a, b, 0)` at `0x41A067` and the constructor at `0x41961D`.
//! `Mem_Alloc` (`0x40E923`), `Mem_Free` (`0x40E934`) and the GZ allocator service all end in them.
//! Nothing else reads the allocator's state or its blocks' headers.
//!
//! The patch points the allocate and free slots at its own functions:
//!
//! - Allocations with flags 0 come from mimalloc, which aligns them as the game's allocator does
//!   (8 bytes at least). Allocations with other flags and aligned allocations stay with the
//!   game's allocator.
//! - A free goes to mimalloc when mimalloc owns the block and to the game's free otherwise, so
//!   blocks allocated before the patch, or by the original allocator since, are freed where they
//!   came from.
//!
//! The game's own memory statistics, if any, then miss mimalloc's blocks; the report gives
//! mimalloc's commit and the process's private bytes instead.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use libmimalloc_sys as mi;
use serde_json::{Value, json};
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const VARIABLE: &str = "PLUMB_PATCH_ALLOC";
/// The thunks, `jmp [slot]`, and their slots. SecuROM fills the slots at startup, so what they
/// hold on disk isn't what they hold when the plugin runs.
const ALLOC_THUNK: usize = 0x0041_a02d;
const ALLOC_SLOT: usize = 0x01eb_d56c;
const FREE_THUNK: usize = 0x0041_94d3;
const FREE_SLOT: usize = 0x01eb_7ae4;
/// mimalloc's `mi_option_arena_reserve`, in KiB.
const OPTION_ARENA_RESERVE: i32 = 23;
const ARENA_RESERVE_KIB: i32 = 64 * 1024;

type AllocFn = unsafe extern "thiscall" fn(usize, usize, u32) -> *mut c_void;
type FreeFn = unsafe extern "thiscall" fn(usize, *mut c_void);

static ENABLED: AtomicBool = AtomicBool::new(false);
static ORIGINAL_ALLOC: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_FREE: AtomicUsize = AtomicUsize::new(0);
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static FLAGGED: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);
static FOREIGN_FREES: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
/// The smallest alignment among the game allocator's blocks freed since, as a hint to its
/// guarantee.
static FOREIGN_ALIGNMENT: AtomicUsize = AtomicUsize::new(4096);

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn install() -> Result<Option<String>, String> {
    match super::var(VARIABLE).as_deref() {
        Some("off") | Some("0") => return Ok(None),
        None | Some("mimalloc") | Some("on") | Some("1") => {}
        Some(v) => return Err(format!("{VARIABLE}={v}: expected mimalloc or off")),
    }
    let mut thunk = [0xff, 0x25, 0, 0, 0, 0];
    thunk[2..].copy_from_slice(&(ALLOC_SLOT as u32).to_le_bytes());
    crate::game::expect_bytes("allocate thunk", ALLOC_THUNK, &thunk)?;
    thunk[2..].copy_from_slice(&(FREE_SLOT as u32).to_le_bytes());
    crate::game::expect_bytes("free thunk", FREE_THUNK, &thunk)?;
    let (alloc_target, free_target) = unsafe { (*(ALLOC_SLOT as *const usize), *(FREE_SLOT as *const usize)) };
    if alloc_target == 0 || free_target == 0 {
        return Err("the allocator slots aren't filled yet".into());
    }
    ORIGINAL_ALLOC.store(alloc_target, Ordering::Relaxed);
    ORIGINAL_FREE.store(free_target, Ordering::Relaxed);
    unsafe {
        mi::mi_option_set(OPTION_ARENA_RESERVE, ARENA_RESERVE_KIB as _);
        // Initializes mimalloc before the first game allocation reaches it.
        mi::mi_free(mi::mi_malloc(16));
        super::write_protected(FREE_SLOT, &(free as FreeFn as usize as u32).to_le_bytes())?;
        super::write_protected(ALLOC_SLOT, &(alloc as AllocFn as usize as u32).to_le_bytes())?;
    }
    ENABLED.store(true, Ordering::Relaxed);
    Ok(Some(format!(
        "mimalloc; the game's allocate and free were at {alloc_target:#x} and {free_target:#x}"
    )))
}

unsafe extern "thiscall" fn alloc(this: usize, size: usize, flags: u32) -> *mut c_void {
    if flags != 0 {
        FLAGGED.fetch_add(1, Ordering::Relaxed);
        let original: AllocFn = unsafe { std::mem::transmute(ORIGINAL_ALLOC.load(Ordering::Relaxed)) };
        return unsafe { original(this, size, flags) };
    }
    ALLOCS.fetch_add(1, Ordering::Relaxed);
    let block = unsafe { mi::mi_malloc(size) };
    if block.is_null() {
        FAILED.fetch_add(1, Ordering::Relaxed);
    }
    block
}

unsafe extern "thiscall" fn free(this: usize, block: *mut c_void) {
    if block.is_null() {
        return;
    }
    if unsafe { mi::mi_is_in_heap_region(block) } {
        FREES.fetch_add(1, Ordering::Relaxed);
        unsafe { mi::mi_free(block) };
    } else {
        FOREIGN_FREES.fetch_add(1, Ordering::Relaxed);
        FOREIGN_ALIGNMENT.fetch_min(1 << (block as usize).trailing_zeros().min(12), Ordering::Relaxed);
        let original: FreeFn = unsafe { std::mem::transmute(ORIGINAL_FREE.load(Ordering::Relaxed)) };
        unsafe { original(this, block) };
    }
}

pub fn report() -> Value {
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    let mut memory = json!({
        "private_mb": counters.PagefileUsage as f64 / 1e6,
        "peak_private_mb": counters.PeakPagefileUsage as f64 / 1e6,
        "working_set_mb": counters.WorkingSetSize as f64 / 1e6,
    });
    if enabled() {
        let (commit, peak_commit) = mimalloc_commit();
        memory["mimalloc_commit_mb"] = json!(commit as f64 / 1e6);
        memory["mimalloc_peak_commit_mb"] = json!(peak_commit as f64 / 1e6);
    }
    json!({
        "mode": if enabled() { "mimalloc" } else { "off" },
        "allocs": ALLOCS.load(Ordering::Relaxed),
        "flagged_allocs": FLAGGED.load(Ordering::Relaxed),
        "frees": FREES.load(Ordering::Relaxed),
        "foreign_frees": FOREIGN_FREES.load(Ordering::Relaxed),
        "failed": FAILED.load(Ordering::Relaxed),
        "foreign_alignment": FOREIGN_ALIGNMENT.load(Ordering::Relaxed),
        "slots_intact": slots_intact(),
        "memory": memory,
    })
}

/// Counters for the memory log.
pub struct Stats {
    pub allocs: u64,
    pub foreign_frees: u64,
    pub commit: usize,
    pub peak_commit: usize,
    pub intact: bool,
}

/// The counters and mimalloc's commit, when the patch is on.
pub fn stats() -> Option<Stats> {
    if !enabled() {
        return None;
    }
    let (commit, peak_commit) = mimalloc_commit();
    Some(Stats {
        allocs: ALLOCS.load(Ordering::Relaxed),
        foreign_frees: FOREIGN_FREES.load(Ordering::Relaxed),
        commit,
        peak_commit,
        intact: slots_intact(),
    })
}

/// mimalloc's committed bytes and their peak.
fn mimalloc_commit() -> (usize, usize) {
    let (mut elapsed, mut user, mut system, mut rss, mut peak_rss, mut commit, mut peak_commit, mut faults) =
        (0, 0, 0, 0, 0, 0, 0, 0);
    unsafe {
        mi::mi_process_info(
            &mut elapsed,
            &mut user,
            &mut system,
            &mut rss,
            &mut peak_rss,
            &mut commit,
            &mut peak_commit,
            &mut faults,
        )
    };
    (commit, peak_commit)
}

/// Whether both slots still point at the patch's functions.
fn slots_intact() -> bool {
    enabled()
        && unsafe {
            *(ALLOC_SLOT as *const usize) == alloc as AllocFn as usize
                && *(FREE_SLOT as *const usize) == free as FreeFn as usize
        }
}

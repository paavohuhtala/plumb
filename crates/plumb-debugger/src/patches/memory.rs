//! `memory_log = <minutes>`: one line of memory figures every few minutes, appended to
//! `plumb-memory.log` next to the plugin. Off unless set; `0` is off. A log over 1 MB at the start
//! of a session moves to `plumb-memory.log.1`, replacing the one there.
//!
//! Each line has the local time, the game state, the process's private bytes and their peak, the
//! address space in use against the total (2 GB, or 4 GB for a large-address-aware executable),
//! and with the allocator patch mimalloc's commit, its peak and the allocation counters.

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::log;

const FILE: &str = "plumb-memory.log";
const ROTATE_AT: u64 = 1_000_000;

static MINUTES: AtomicU32 = AtomicU32::new(0);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

pub fn enabled() -> bool {
    MINUTES.load(Ordering::Relaxed) != 0
}

pub fn install(minutes: u32) -> Result<Option<String>, String> {
    if minutes == 0 {
        return Ok(None);
    }
    MINUTES.store(minutes, Ordering::Relaxed);
    if let Some(dir) = log::plugin_dir() {
        log::rotate(&dir.join(FILE), ROTATE_AT);
    }
    let (_, total) = address_space();
    append(&format!(
        "{} session start: {} MB of address space; allocator patch {}",
        log::now(),
        total,
        if super::alloc::enabled() { "on" } else { "off" }
    ));
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    write_line();
    Ok(Some(format!("memory figures every {minutes} min to {FILE}")))
}

/// Called from the plugin's own thread; writes a line when one is due.
pub fn tick() {
    let minutes = MINUTES.load(Ordering::Relaxed);
    if minutes == 0 {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(60 * minutes as u64)) {
        return;
    }
    *last = Some(Instant::now());
    drop(last);
    write_line();
}

fn write_line() {
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    let (used, total) = address_space();
    let mut line = format!(
        "{} state {:#010x} private {} MB peak {} MB address space {} of {} MB",
        log::now(),
        crate::main_thread::state(),
        counters.PagefileUsage / 1_000_000,
        counters.PeakPagefileUsage / 1_000_000,
        used,
        total
    );
    if let Some(stats) = super::alloc::stats() {
        line.push_str(&format!(
            " mimalloc commit {} MB peak {} MB allocs {} foreign frees {} slots {}",
            stats.commit / 1_000_000,
            stats.peak_commit / 1_000_000,
            stats.allocs,
            stats.foreign_frees,
            if stats.intact { "intact" } else { "CHANGED" }
        ));
    }
    append(&line);
}

/// Address space in use and in all, in MB.
fn address_space() -> (u64, u64) {
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    unsafe { GlobalMemoryStatusEx(&mut status) };
    (
        (status.ullTotalVirtual - status.ullAvailVirtual) / 1_000_000,
        status.ullTotalVirtual / 1_000_000,
    )
}

fn append(line: &str) {
    let Some(path) = log::plugin_dir().map(|dir| dir.join(FILE)) else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

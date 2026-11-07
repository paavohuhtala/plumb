//! `PLUMB_PATCH_MEMORY_LOG=<minutes>`: one line of memory figures every few minutes, appended to
//! `plumb-memory.log` next to the plugin. On by default, every minute, when the allocator patch
//! is on; `0` turns it off.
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
use windows_sys::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::log;

const VARIABLE: &str = "PLUMB_PATCH_MEMORY_LOG";
const FILE: &str = "plumb-memory.log";

static MINUTES: AtomicU32 = AtomicU32::new(0);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

pub fn enabled() -> bool {
    MINUTES.load(Ordering::Relaxed) != 0
}

pub fn install() -> Result<Option<String>, String> {
    let minutes = match super::var(VARIABLE) {
        Some(v) => v
            .parse::<u32>()
            .map_err(|_| format!("{VARIABLE}={v}: expected minutes"))?,
        None if super::alloc::enabled() => 1,
        None => 0,
    };
    if minutes == 0 {
        return Ok(None);
    }
    MINUTES.store(minutes, Ordering::Relaxed);
    let (_, total) = address_space();
    append(&format!(
        "{} session start: {} MB of address space; allocator patch {}",
        now(),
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
        now(),
        super::state(),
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

fn now() -> String {
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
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

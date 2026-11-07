//! Experimental load-time patches ([docs/research/load-times.md]). Each one is off unless its
//! setting is given when the game starts; with none given, nothing here touches the game.
//!
//! | Variable | Patch |
//! |---|---|
//! | `PLUMB_PATCH_PREFETCH=onepass\|budget:<ms>\|count` | [`prefetch`]: the prefetch pump's per-frame spin |
//! | `PLUMB_PATCH_ALLOC=mimalloc` | [`alloc`]: the game allocator replaced by mimalloc |
//! | `PLUMB_PATCH_SEGMENTS=memo\|count` | [`segments`]: per-key memo for the segment lookup |
//! | `PLUMB_PATCH_PRESENT_THROTTLE=<ms>\|nowait` | [`present`]: fewer presents while loading |
//! | `PLUMB_PATCH_REFPACK=1\|verify` | [`refpack`]: a faster RefPack decoder |
//! | `PLUMB_PATCH_MEMORY_LOG=<minutes>` | [`memory`]: memory figures to `plumb-memory.log` |
//!
//! A game started without the launcher reads the same settings from `plumb-debugger.toml` next to
//! the plugin ([`config`]); the environment takes precedence. Each patch checks the bytes it
//! changes or hooks first and stays off on a mismatch.

pub mod alloc;
pub mod config;
pub mod decode;
pub mod memory;
pub mod prefetch;
pub mod present;
pub mod refpack;
pub mod segments;

use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::log;

/// Game states ([docs/research/game-automation.md]).
pub const STATE_HOOD: u32 = 0xabea_28c7;
pub const STATE_LOT: u32 = 0x0bea_28c2;

/// The game state as of the last main-thread pump; 0 before the state machine exists.
static STATE: AtomicU32 = AtomicU32::new(0);

/// The value of a patch variable, if set and not empty: from the environment, else from
/// `plumb-debugger.toml`.
pub(crate) fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .or_else(|| config::get(name))
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
}

/// Installs the patches whose variables are set. Called before the game's main thread runs.
pub fn install() {
    let results = [
        ("alloc", alloc::install()),
        ("prefetch", prefetch::install()),
        ("segments", segments::install()),
        ("present", present::install()),
        ("refpack", refpack::install()),
        // After the allocator, whose state decides its default.
        ("memory log", memory::install()),
    ];
    for (name, result) in results {
        match result {
            Ok(Some(mode)) => log::line(format_args!("patch {name}: {mode}")),
            Ok(None) => {}
            Err(problem) => log::line(format_args!("patch {name} unavailable: {problem}")),
        }
    }
}

/// Whether any patch is on.
pub fn any() -> bool {
    alloc::enabled()
        || prefetch::enabled()
        || segments::enabled()
        || present::enabled()
        || refpack::enabled()
        || memory::enabled()
}

/// Called on the main thread between frames.
pub fn on_pump(state: u32) {
    if STATE.swap(state, Ordering::Relaxed) != state {
        segments::on_state(state);
    }
}

/// The game state as of the last pump.
pub fn state() -> u32 {
    STATE.load(Ordering::Relaxed)
}

/// Whether the game is loading: neither in the neighbourhood view nor on a lot.
pub fn loading() -> bool {
    let state = state();
    state != STATE_HOOD && state != STATE_LOT
}

/// Each patch's mode and counters.
pub fn report() -> Value {
    json!({
        "alloc": alloc::report(),
        "prefetch": prefetch::report(),
        "segments": segments::report(),
        "present": present::report(),
        "refpack": refpack::report(),
    })
}

/// The performance counter.
pub(crate) fn ticks() -> u64 {
    let mut t = 0i64;
    unsafe { QueryPerformanceCounter(&mut t) };
    t as u64
}

/// Performance counter ticks in milliseconds.
pub(crate) fn ms(ticks: u64) -> f64 {
    let mut frequency = 0i64;
    unsafe { QueryPerformanceFrequency(&mut frequency) };
    ticks as f64 * 1000.0 / frequency.max(1) as f64
}

/// Overwrites code at `address` after checking that it holds `expected`.
pub(crate) unsafe fn patch_code(address: usize, expected: &[u8], new: &[u8]) -> Result<(), String> {
    crate::game::expect_bytes("patch site", address, expected)?;
    unsafe { write_protected(address, new) }
}

/// Writes `bytes` at `address`, lifting the page protection for the write.
pub(crate) unsafe fn write_protected(address: usize, bytes: &[u8]) -> Result<(), String> {
    unsafe {
        let mut old = 0;
        if VirtualProtect(address as _, bytes.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(format!("VirtualProtect {address:#x} failed"));
        }
        if bytes.len() == 4 && address.is_multiple_of(4) {
            // A single aligned store, so a thread jumping through a pointer sees the old or the new one.
            let value = u32::from_le_bytes(bytes.try_into().unwrap());
            (*(address as *const AtomicU32)).store(value, Ordering::SeqCst);
        } else {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
        }
        VirtualProtect(address as _, bytes.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), address as _, bytes.len());
    }
    Ok(())
}

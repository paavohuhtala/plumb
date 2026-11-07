//! Load-time patches ([docs/research/load-times.md]). They speed up test runs; they belong in a
//! separate plugin once that exists, so they use only the plugin's shared layer (settings, log,
//! code writes, the main thread's pump) and install whether or not the debugger's VM hooks do.
//!
//! | Setting | Default | Patch |
//! |---|---|---|
//! | `alloc = "mimalloc" \| "off"` | on | [`alloc`]: the game allocator replaced by mimalloc |
//! | `loadscreen = <factor>` | off | [`loadscreen`]: the loading screens' animation plays faster |
//! | `refpack = "on" \| "verify"` | off | [`refpack`]: a faster RefPack decoder |
//! | `memory_log = <minutes>` | off | [`memory`]: memory figures to `plumb-memory.log` |
//!
//! The settings are the `[patches]` table ([`crate::settings`]). Each patch checks the bytes it
//! changes or hooks first and stays off on a mismatch.

pub mod alloc;
pub mod loadscreen;
pub mod memory;
pub mod refpack;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::log;
use crate::settings::Patches;

/// How often the patch counters are logged.
const STATS_INTERVAL: Duration = Duration::from_secs(60);

static LAST_STATS: Mutex<Option<Instant>> = Mutex::new(None);

/// Installs the patches that are on. Called before the game's main thread runs.
pub fn install(settings: &Patches) {
    let results = [
        ("alloc", alloc::install(settings.alloc)),
        ("refpack", refpack::install(settings.refpack)),
        ("loadscreen", loadscreen::install(settings.loadscreen)),
        ("memory log", memory::install(settings.memory_log)),
    ];
    for (name, result) in results {
        match result {
            Ok(Some(mode)) => log::line(format_args!("patch {name}: {mode}")),
            Ok(None) => {}
            Err(problem) => log::line(format_args!("patch {name} unavailable: {problem}")),
        }
    }
    *LAST_STATS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

/// Whether any patch is on.
pub fn any() -> bool {
    alloc::enabled() || refpack::enabled() || loadscreen::enabled() || memory::enabled()
}

/// Called from the plugin's own thread every few dozen milliseconds: the memory log, and the
/// counters to the plugin log once a minute.
pub fn tick() {
    memory::tick();
    let mut last = LAST_STATS.lock().unwrap_or_else(|e| e.into_inner());
    if any() && last.is_some_and(|t| t.elapsed() >= STATS_INTERVAL) {
        *last = Some(Instant::now());
        drop(last);
        log::line(format_args!("patches: {}", report()));
    }
}

/// Each patch's mode and counters.
pub fn report() -> Value {
    json!({
        "alloc": alloc::report(),
        "refpack": refpack::report(),
        "loadscreen": loadscreen::report(),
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

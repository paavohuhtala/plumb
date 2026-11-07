//! Keeps the plugin's panics out of the game. A detour runs on a game thread inside the game's
//! own call, where an unwinding panic would abort the process; each detour runs its own code
//! through [`guarded`] and calls the original outside it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::log;

/// How many panics are logged; the rest are only counted.
const LOGGED: u32 = 16;

static PANICS: AtomicU32 = AtomicU32::new(0);

/// Runs a detour's own code. A panic is logged and gives `fallback` instead.
pub fn guarded<T>(what: &str, fallback: T, f: impl FnOnce() -> T) -> T {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(_) => {
            if PANICS.fetch_add(1, Ordering::Relaxed) < LOGGED {
                log::try_line(format_args!("{what} panicked; the game's call goes on without it"));
            }
            fallback
        }
    }
}

/// The panics caught so far.
pub fn panics() -> u32 {
    PANICS.load(Ordering::Relaxed)
}

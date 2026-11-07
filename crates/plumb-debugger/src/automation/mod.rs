//! Driving the game for tests and research: cheats, framework messages, a state report and
//! skipping the intro and the pack notice, requested over the control channel ([`crate::control`]).
//! Design: `docs/research/game-automation.md`.

mod engine;
mod main_thread;

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use minhook::MinHook;
use serde::Serialize;

use crate::detour::guarded;
use crate::log;

/// Set by the launcher (`plumb game run`): `1` skips the intro movies.
const SKIP_INTRO_VARIABLE: &str = "PLUMB_GAME_SKIP_INTRO";
/// The same for games started without the launcher: `skip_intro = true` in `plumb-debugger.toml`
/// ([`crate::settings`]), or this variable.
const SKIP_INTRO_SETTING: &str = "PLUMB_PATCH_SKIP_INTRO";
/// Set by the launcher: `1` skips the notice about packs without a sub-neighbourhood, a modal
/// dialog that keeps the game paused until it is closed.
const SKIP_NOTICE_VARIABLE: &str = "PLUMB_GAME_SKIP_NOTICE";
const MAIN_THREAD_TIMEOUT: Duration = Duration::from_secs(10);

static SKIP_INTRO: AtomicBool = AtomicBool::new(false);
static SKIP_NOTICE: AtomicBool = AtomicBool::new(false);
static ORIGINAL_PACK_NOTICE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_MOVIE_START: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_MODE_SET: AtomicUsize = AtomicUsize::new(0);
static MODE_HOOKED: AtomicBool = AtomicBool::new(false);
/// The last lot mode the game set, plus one (0: none seen).
static LOT_MODE: AtomicU32 = AtomicU32::new(0);

type MovieStartFn = unsafe extern "thiscall" fn(usize, usize, u32) -> u8;
type PackNoticeFn = unsafe extern "thiscall" fn(usize) -> u8;
type ModeSetFn = unsafe extern "thiscall" fn(usize, u32, u32) -> usize;

/// Verifies the engine addresses and installs the hooks automation needs from the start.
pub fn install() -> Result<(), String> {
    engine::verify()?;
    SKIP_INTRO.store(
        std::env::var(SKIP_INTRO_VARIABLE).is_ok_and(|v| v == "1")
            || crate::patches::var(SKIP_INTRO_SETTING).and_then(|v| crate::settings::flag(&v)) == Some(true),
        Ordering::Relaxed,
    );
    SKIP_NOTICE.store(
        std::env::var(SKIP_NOTICE_VARIABLE).is_ok_and(|v| v == "1"),
        Ordering::Relaxed,
    );
    unsafe {
        let target = engine::MOVIE_START as *mut c_void;
        let original = MinHook::create_hook(target, movie_start_hook as MovieStartFn as *mut c_void)
            .map_err(|status| format!("create movie hook: {status:?}"))?;
        ORIGINAL_MOVIE_START.store(original as usize, Ordering::Relaxed);
        MinHook::enable_hook(target).map_err(|status| format!("enable movie hook: {status:?}"))?;
        let target = engine::PACK_NOTICE as *mut c_void;
        let original = MinHook::create_hook(target, pack_notice_hook as PackNoticeFn as *mut c_void)
            .map_err(|status| format!("create notice hook: {status:?}"))?;
        ORIGINAL_PACK_NOTICE.store(original as usize, Ordering::Relaxed);
        MinHook::enable_hook(target).map_err(|status| format!("enable notice hook: {status:?}"))?;
    }
    main_thread::install()?;
    log::line(format_args!(
        "automation ready; intro {}, pack notice {}",
        if SKIP_INTRO.load(Ordering::Relaxed) {
            "skipped"
        } else {
            "plays"
        },
        if SKIP_NOTICE.load(Ordering::Relaxed) {
            "skipped"
        } else {
            "shown"
        },
    ));
    Ok(())
}

unsafe extern "thiscall" fn movie_start_hook(state: usize, name: usize, flag: u32) -> u8 {
    if SKIP_INTRO.load(Ordering::Relaxed) {
        return 0;
    }
    let original: MovieStartFn = unsafe { std::mem::transmute(ORIGINAL_MOVIE_START.load(Ordering::Relaxed)) };
    unsafe { original(state, name, flag) }
}

unsafe extern "thiscall" fn pack_notice_hook(view: usize) -> u8 {
    if SKIP_NOTICE.load(Ordering::Relaxed) {
        return 0;
    }
    let original: PackNoticeFn = unsafe { std::mem::transmute(ORIGINAL_PACK_NOTICE.load(Ordering::Relaxed)) };
    unsafe { original(view) }
}

unsafe extern "thiscall" fn mode_set_hook(manager: usize, mode: u32, flag: u32) -> usize {
    guarded("lot mode hook", (), || {
        LOT_MODE.store(mode.wrapping_add(1), Ordering::Relaxed)
    });
    let original: ModeSetFn = unsafe { std::mem::transmute(ORIGINAL_MODE_SET.load(Ordering::Relaxed)) };
    unsafe { original(manager, mode, flag) }
}

/// Hooks the lot mode manager once it exists, so the state report knows the mode. Main thread.
fn hook_mode_manager() {
    if MODE_HOOKED.load(Ordering::Relaxed) {
        return;
    }
    let Some(target) = engine::mode_setter() else { return };
    MODE_HOOKED.store(true, Ordering::Relaxed);
    unsafe {
        let target = target as *mut c_void;
        match MinHook::create_hook(target, mode_set_hook as ModeSetFn as *mut c_void) {
            Ok(original) => {
                ORIGINAL_MODE_SET.store(original as usize, Ordering::Relaxed);
                if let Err(status) = MinHook::enable_hook(target) {
                    log::line(format_args!("enable mode hook: {status:?}"));
                }
            }
            Err(status) => log::line(format_args!("create mode hook: {status:?}")),
        }
    }
}

/// What the game is doing, for clients to wait on.
#[derive(Serialize)]
pub struct State {
    /// The game state ID (`0` before the state machine exists).
    pub state: u32,
    /// The last lot mode the game set since the plugin started watching.
    pub lot_mode: Option<u32>,
    pub paused: Option<bool>,
    /// The clock's speed: 1 normal, 2 fast, 3 ultra.
    pub speed: Option<u32>,
    pub intro_skipped: bool,
    pub notice_skipped: bool,
}

pub fn state() -> Result<State, String> {
    main_thread::run(MAIN_THREAD_TIMEOUT, || {
        hook_mode_manager();
        State {
            state: engine::game_state().unwrap_or(0),
            lot_mode: LOT_MODE.load(Ordering::Relaxed).checked_sub(1),
            paused: engine::paused(),
            speed: engine::speed(),
            intro_skipped: SKIP_INTRO.load(Ordering::Relaxed),
            notice_skipped: SKIP_NOTICE.load(Ordering::Relaxed),
        }
    })
}

/// The game's main thread.
pub fn main_thread() -> u32 {
    main_thread::id()
}

/// The game state (0 before the state machine exists) and the last lot mode set, for the load
/// profile's timeline. Main thread.
pub fn screen() -> (u32, Option<u32>) {
    let state = engine::game_state_if_created().unwrap_or(0);
    if state != 0 {
        hook_mode_manager();
    }
    (state, LOT_MODE.load(Ordering::Relaxed).checked_sub(1))
}

/// Runs `job` on the game's main thread, between frames.
pub fn on_main_thread<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    main_thread::run(MAIN_THREAD_TIMEOUT, job)
}

pub fn cheat(line: &str) -> Result<(), String> {
    let line = engine::c_line(line)?;
    main_thread::run(MAIN_THREAD_TIMEOUT, move || {
        hook_mode_manager();
        engine::run_cheat(&line)
    })?
}

pub fn post(kind: u32, data1: u32, data2: u32) -> Result<(), String> {
    main_thread::run(MAIN_THREAD_TIMEOUT, move || {
        hook_mode_manager();
        engine::post_message(kind, data1, data2)
    })?
}

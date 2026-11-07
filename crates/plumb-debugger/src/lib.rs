//! In-game debugger plugin, loaded into The Sims 2 as an `.asi` ([docs/debugger.md]).
//!
//! The spike: hooks the VM's per-node step function and VM error exceptions and writes what it sees
//! to `plumb-debugger.log` next to the plugin. Automation ([`automation`]) runs cheats, posts
//! framework messages and reports the game state for clients of the control channel ([`control`]),
//! which also takes screenshots ([`capture`]).
//!
//! Builds only for `i686-pc-windows-msvc`; on other targets the crate is empty.
#![cfg(all(windows, target_arch = "x86"))]

mod automation;
mod capture;
mod control;
mod game;
mod hooks;
mod log;
mod patches;
mod profile;
mod testing;
mod timers;

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{HINSTANCE, TRUE};
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_F9, VK_SHIFT};

static MODULE: AtomicUsize = AtomicUsize::new(0);

/// Number of nodes to log after the sample hotkey (Ctrl+Shift+F9).
const SAMPLE_NODES: u32 = 32;
/// How often the statistics line is written.
const STATS_INTERVAL: Duration = Duration::from_secs(10);
/// How often the patch counters are logged.
const PATCH_STATS_INTERVAL: Duration = Duration::from_secs(60);

/// # Safety
/// Called by the Windows loader only.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(module: HINSTANCE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module as usize, Ordering::Relaxed);
        unsafe { DisableThreadLibraryCalls(module) };
        // The loader lock is held here; everything else happens on our own thread.
        std::thread::spawn(run);
    }
    TRUE
}

fn run() {
    profile::own_thread();
    log::open(MODULE.load(Ordering::Relaxed));
    log::line(format_args!("plumb-debugger {} loaded", env!("CARGO_PKG_VERSION")));
    if let Err(problem) = game::check_executable() {
        log::line(format_args!("not hooking: {problem}"));
        return;
    }
    // First, so the allocator is swapped as early as possible.
    patches::install();
    if let Err(problem) = testing::verify() {
        log::line(format_args!("tests unavailable: {problem}"));
    }
    if let Err(problem) = capture::install() {
        log::line(format_args!("screenshots unavailable: {problem}"));
    }
    // Before the VM hooks, so the intro hook is in place before the game's main thread runs.
    match automation::install() {
        Ok(()) => {
            if let Err(problem) = profile::install(automation::main_thread()) {
                log::line(format_args!("load profile unavailable: {problem}"));
            }
            if let Err(problem) = timers::install(automation::main_thread()) {
                log::line(format_args!("function timers unavailable: {problem}"));
            }
            control::start();
        }
        Err(problem) => log::line(format_args!("automation unavailable: {problem}")),
    }
    if let Err(problem) = hooks::install() {
        log::line(format_args!("hooks failed: {problem}"));
        return;
    }
    log::line(format_args!(
        "hooks installed; Ctrl+Shift+F9 logs the next {SAMPLE_NODES} nodes"
    ));

    let mut was_down = false;
    let mut last_stats = std::time::Instant::now();
    let mut last_patch_stats = std::time::Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let down = key_down(VK_CONTROL) && key_down(VK_SHIFT) && key_down(VK_F9);
        if down && !was_down {
            hooks::request_samples(SAMPLE_NODES);
        }
        was_down = down;
        patches::memory::tick();
        if last_stats.elapsed() >= STATS_INTERVAL {
            hooks::log_stats(last_stats.elapsed());
            if patches::any() && last_patch_stats.elapsed() >= PATCH_STATS_INTERVAL {
                log::line(format_args!("patches: {}", patches::report()));
                last_patch_stats = std::time::Instant::now();
            }
            last_stats = std::time::Instant::now();
        }
    }
}

fn key_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) as u16 & 0x8000 != 0 }
}

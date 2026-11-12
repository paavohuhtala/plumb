//! The plugin's entry point. `DllMain` installs what must be in place before the game goes on:
//! the settings, the log, the patches, and the message pump and intro hooks. The plugin's own
//! thread then installs the debugger, watches the sample hotkey and writes the statistics lines.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HINSTANCE, TRUE};
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_F9, VK_SHIFT};

use crate::detour::guarded;
use crate::{automation, capture, config, control, game, hooks, log, main_thread, patches, profile, testing, timers};

/// Number of nodes to log after the sample hotkey (Ctrl+Shift+F9).
const SAMPLE_NODES: u32 = 32;
/// How often the statistics line is written.
const STATS_INTERVAL: Duration = Duration::from_secs(10);

/// Whether the executable check passed.
static CHECKED: AtomicBool = AtomicBool::new(false);
/// Whether the message pump is hooked.
static PUMP: AtomicBool = AtomicBool::new(false);
/// Whether automation is installed.
static AUTOMATION: AtomicBool = AtomicBool::new(false);

/// # Safety
/// Called by the Windows loader only.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(module: HINSTANCE, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        unsafe { DisableThreadLibraryCalls(module) };
        // The loader lock is held here: nothing below loads a library or waits for a thread.
        let module = module as usize;
        guarded("plugin start", (), || early(module));
        let _ = std::thread::Builder::new().spawn(run);
    }
    TRUE
}

/// What goes in before the loader returns, so the game's main thread, which runs alongside,
/// can't get past it first.
fn early(module: usize) {
    log::open(module);
    log::line(format_args!(
        "plumb-debugger {} loaded at {}",
        env!("CARGO_PKG_VERSION"),
        log::now()
    ));
    if let Err(problem) = game::check_executable() {
        log::line(format_args!("not patching or hooking: {problem}"));
        return;
    }
    CHECKED.store(true, Ordering::Relaxed);
    // First, so the allocator is swapped as early as possible.
    patches::install(&config::get().patches);
    match main_thread::install() {
        Ok(()) => PUMP.store(true, Ordering::Relaxed),
        Err(problem) => {
            log::line(format_args!("main thread unavailable: {problem}"));
            return;
        }
    }
    match automation::install() {
        Ok(()) => AUTOMATION.store(true, Ordering::Relaxed),
        Err(problem) => log::line(format_args!("automation unavailable: {problem}")),
    }
}

fn run() {
    profile::own_thread();
    if !CHECKED.load(Ordering::Relaxed) {
        return;
    }
    let debugger = match install_debugger() {
        Ok(()) => {
            log::line(format_args!(
                "hooks installed; Ctrl+Shift+F9 logs the next {SAMPLE_NODES} nodes"
            ));
            true
        }
        Err(problem) => {
            log::line(format_args!("debugger unavailable: {problem}"));
            false
        }
    };

    let mut was_down = false;
    let mut last_stats = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(50));
        if debugger {
            let down = key_down(VK_CONTROL) && key_down(VK_SHIFT) && key_down(VK_F9);
            if down && !was_down {
                hooks::request_samples(SAMPLE_NODES);
            }
            was_down = down;
            if last_stats.elapsed() >= STATS_INTERVAL {
                hooks::log_stats(last_stats.elapsed());
                last_stats = Instant::now();
            }
        }
        patches::tick();
    }
}

/// The debugger: tests, screenshots, the load profile, the control channel and the VM hooks.
fn install_debugger() -> Result<(), String> {
    game::check_vm()?;
    hooks::HISTORY.configure(config::get().debugger.history);
    if let Err(problem) = testing::verify() {
        log::line(format_args!("tests unavailable: {problem}"));
    }
    if let Err(problem) = capture::install() {
        log::line(format_args!("screenshots unavailable: {problem}"));
    }
    if PUMP.load(Ordering::Relaxed) {
        main_thread::on_pump(testing::on_pump);
        main_thread::on_pump(hooks::on_pump);
        main_thread::on_pump(|_| profile::on_pump());
        if let Err(problem) = profile::install(main_thread::id()) {
            log::line(format_args!("load profile unavailable: {problem}"));
        }
        if let Err(problem) = timers::install(main_thread::id()) {
            log::line(format_args!("function timers unavailable: {problem}"));
        }
    }
    if AUTOMATION.load(Ordering::Relaxed) {
        control::start();
    }
    hooks::install().map_err(|problem| format!("hooks failed: {problem}"))
}

fn key_down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) as u16 & 0x8000 != 0 }
}

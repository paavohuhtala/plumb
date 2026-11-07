//! `PLUMB_PATCH_LOADSCREEN=<factor>`: the loading screens' animation plays `<factor>` times as fast.
//!
//! The startup, neighbourhood and lot loading screens play a frame animation (the tiles and the
//! progress bar) in a window class of their own (vtable `0x11D5D10`). Their controllers give it an
//! end frame and wait until it has played up to it: the startup screen before it moves on, the
//! neighbourhood and lot screens before they pass each progress message on to the loader. On a
//! fast machine the animation, not the loading, decides when the neighbourhood or the lot appears.
//!
//! The window's update (`0x427550`) adds the time since its last update to an accumulator and
//! decodes one frame per frame duration in it, at most four per update. The patch multiplies the
//! time it reads (the call to the timer read at `0x427588`), so the same frames are decoded in the
//! same order, just sooner. Nothing else reads that time.
//!
//! The main menu's neighbourhood previews are windows of the same class, so the patch scales only
//! the windows that a loading screen's controller set up. Both controllers set the end frame of a
//! new window right after loading its animation, from call sites of their own; a hook on the end
//! frame setter (`0x427792`) marks the window when the call returns there, and a hook on the
//! window's destructor (`0x4277DB`) forgets it. Every window's scaled and unscaled updates go to
//! the plugin log when it closes.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use minhook::MinHook;
use serde_json::{Value, json};

use crate::detour::guarded;
use crate::log;

const VARIABLE: &str = "PLUMB_PATCH_LOADSCREEN";
/// `call sub_eb90ab` (the timer read, `fastcall(timer) -> elapsed`) in the animation's update.
const CALL_SITE: usize = 0x0042_7588;
const CALL_BYTES: [u8; 5] = [0xe8, 0x1e, 0x1b, 0xa9, 0x00];
const TIMER_ELAPSED: usize = 0x00eb_90ab;
/// The end frame setter, `thiscall(animation, frame)`; the animation is the window's base at `+0xE8`.
const SET_END: usize = 0x0042_7792;
const SET_END_BYTES: [u8; 7] = [0x8b, 0x44, 0x24, 0x04, 0x56, 0x8b, 0xf1];
/// The window's destructor, `thiscall(window)`.
const DESTRUCTOR: usize = 0x0042_77db;
const DESTRUCTOR_BYTES: [u8; 6] = [0xb8, 0x77, 0xbb, 0x12, 0x01, 0xe8];
/// Where the end frame setter returns to in the controllers that set up a loading screen: the
/// startup screen (`Startup_Update`) and the neighbourhood and lot screens.
const LOADING_SCREEN_CALLERS: [usize; 2] = [0x005b_0495, 0x005b_1c2c];

const ANIMATION: usize = 0xe8;
const TIMER: usize = 0xf8;
/// The animation's frame count.
const FRAMES: usize = 0x60;

type TimerFn = unsafe extern "fastcall" fn(usize) -> u32;
type DestructorFn = unsafe extern "thiscall" fn(usize) -> usize;

static FACTOR: AtomicU32 = AtomicU32::new(0);
static SCALED: AtomicU64 = AtomicU64::new(0);
static UNSCALED: AtomicU64 = AtomicU64::new(0);
static ORIGINAL_SET_END: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_DESTRUCTOR: AtomicUsize = AtomicUsize::new(0);

/// A window the patch has seen, until it closes.
struct Window {
    address: usize,
    /// The call site that marked it as a loading screen.
    loading_screen: Option<usize>,
    scaled: u64,
    unscaled: u64,
}

static WINDOWS: Mutex<Vec<Window>> = Mutex::new(Vec::new());

pub fn enabled() -> bool {
    FACTOR.load(Ordering::Relaxed) != 0
}

pub fn install() -> Result<Option<String>, String> {
    let Some(value) = super::var(VARIABLE) else {
        return Ok(None);
    };
    if value == "0" {
        return Ok(None);
    }
    let factor = value
        .parse::<u32>()
        .ok()
        .filter(|f| (2..=1000).contains(f))
        .ok_or_else(|| format!("{VARIABLE}={value}: expected 2 to 1000"))?;
    crate::game::expect_bytes("loading screen call", CALL_SITE, &CALL_BYTES)?;
    crate::game::expect_bytes("end frame setter", SET_END, &SET_END_BYTES)?;
    crate::game::expect_bytes("window destructor", DESTRUCTOR, &DESTRUCTOR_BYTES)?;
    unsafe {
        hook(SET_END, set_end_stub as *mut c_void, &ORIGINAL_SET_END)?;
        hook(
            DESTRUCTOR,
            destructor_hook as DestructorFn as *mut c_void,
            &ORIGINAL_DESTRUCTOR,
        )?;
    }
    FACTOR.store(factor, Ordering::Relaxed);
    let rel = (elapsed as TimerFn as usize).wrapping_sub(CALL_SITE + 5) as u32;
    let mut call = [0xe8, 0, 0, 0, 0];
    call[1..].copy_from_slice(&rel.to_le_bytes());
    unsafe { super::patch_code(CALL_SITE, &CALL_BYTES, &call)? };
    Ok(Some(format!("loading screen animation {factor}x")))
}

unsafe fn hook(target: usize, detour: *mut c_void, original: &AtomicUsize) -> Result<(), String> {
    unsafe {
        let trampoline = MinHook::create_hook(target as *mut c_void, detour)
            .map_err(|status| format!("hook {target:#x}: {status:?}"))?;
        original.store(trampoline as usize, Ordering::Relaxed);
        MinHook::enable_hook(target as *mut c_void).map_err(|status| format!("enable hook {target:#x}: {status:?}"))
    }
}

fn windows() -> std::sync::MutexGuard<'static, Vec<Window>> {
    WINDOWS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Calls [`set_end`] with the animation and the return address, then runs the setter.
#[unsafe(naked)]
unsafe extern "C" fn set_end_stub() {
    core::arch::naked_asm!(
        "push ecx",
        "push dword ptr [esp + 4]",
        "push ecx",
        "call {mark}",
        "add esp, 8",
        "pop ecx",
        "jmp dword ptr [{original}]",
        mark = sym set_end,
        original = sym ORIGINAL_SET_END,
    );
}

extern "C" fn set_end(animation: usize, ret: usize) {
    guarded("loadscreen end frame", (), || mark(animation, ret));
}

fn mark(animation: usize, ret: usize) {
    if !LOADING_SCREEN_CALLERS.contains(&ret) {
        return;
    }
    let address = animation - ANIMATION;
    let first = {
        let mut windows = windows();
        match windows.iter_mut().find(|w| w.address == address) {
            Some(w) => w.loading_screen.replace(ret).is_none(),
            None => {
                windows.push(Window {
                    address,
                    loading_screen: Some(ret),
                    scaled: 0,
                    unscaled: 0,
                });
                true
            }
        }
    };
    if first {
        let frames = unsafe { *((animation + FRAMES) as *const u32) };
        log::line(format_args!(
            "loadscreen: window {address:#x} is a loading screen (set up at {ret:#x}, {frames} frames)"
        ));
    }
}

unsafe extern "thiscall" fn destructor_hook(window: usize) -> usize {
    guarded("loadscreen destructor", (), || forget(window));
    let original: DestructorFn = unsafe { std::mem::transmute(ORIGINAL_DESTRUCTOR.load(Ordering::Relaxed)) };
    unsafe { original(window) }
}

fn forget(window: usize) {
    let closed = {
        let mut windows = windows();
        windows
            .iter()
            .position(|w| w.address == window)
            .map(|i| windows.swap_remove(i))
    };
    if let Some(w) = closed {
        let frames = unsafe { *((window + ANIMATION + FRAMES) as *const u32) };
        let kind = match w.loading_screen {
            Some(at) => format!("loading screen set up at {at:#x}"),
            None => "not a loading screen".to_string(),
        };
        log::line(format_args!(
            "loadscreen: window {window:#x} closed ({kind}, {frames} frames): {} scaled and {} unscaled updates",
            w.scaled, w.unscaled
        ));
    }
}

unsafe extern "fastcall" fn elapsed(timer: usize) -> u32 {
    let read: TimerFn = unsafe { std::mem::transmute(TIMER_ELAPSED) };
    let time = unsafe { read(timer) };
    guarded("loadscreen timer", time, || scaled(timer, time))
}

/// The time a window's update reads: scaled for a loading screen.
fn scaled(timer: usize, time: u32) -> u32 {
    let address = timer - TIMER;
    let scale = {
        let mut windows = windows();
        let index = match windows.iter().position(|w| w.address == address) {
            Some(i) => i,
            None => {
                windows.push(Window {
                    address,
                    loading_screen: None,
                    scaled: 0,
                    unscaled: 0,
                });
                windows.len() - 1
            }
        };
        let w = &mut windows[index];
        if w.loading_screen.is_some() {
            w.scaled += 1;
        } else {
            w.unscaled += 1;
        }
        w.loading_screen.is_some()
    };
    if scale {
        SCALED.fetch_add(1, Ordering::Relaxed);
        time.saturating_mul(FACTOR.load(Ordering::Relaxed))
    } else {
        UNSCALED.fetch_add(1, Ordering::Relaxed);
        time
    }
}

pub fn report() -> Value {
    json!({
        "factor": FACTOR.load(Ordering::Relaxed),
        "scaled": SCALED.load(Ordering::Relaxed),
        "unscaled": UNSCALED.load(Ordering::Relaxed),
        "open": windows().len(),
    })
}

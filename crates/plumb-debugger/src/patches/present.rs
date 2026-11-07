//! `PLUMB_PATCH_PRESENT_THROTTLE`: fewer waits in `Present` while the game is loading.
//!
//! While loading, the main thread presents a frame on every pass of its loop, and each `Present`
//! waits for the display's next refresh. Outside the neighbourhood view and lots:
//!
//! - `<ms>`: presents at most one frame per `<ms>` milliseconds and returns `D3D_OK` for the rest
//!   without presenting them, so the loading screen still repaints.
//! - `nowait`: presents through the swap chain with `D3DPRESENT_DONOTWAIT`, which drops the frame
//!   instead of waiting when the GPU or the display is busy.
//!
//! In the neighbourhood view and on lots every frame is presented as usual, so the first frame
//! after loading goes out at once.

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use serde_json::{Value, json};

const VARIABLE: &str = "PLUMB_PATCH_PRESENT_THROTTLE";
const DEVICE_GET_SWAP_CHAIN: usize = 14;
const SWAP_CHAIN_PRESENT: usize = 3;
const UNKNOWN_RELEASE: usize = 2;
const D3DPRESENT_DONOTWAIT: u32 = 1;
const D3DERR_WASSTILLDRAWING: i32 = 0x8876_021c_u32 as i32;

/// 0 off, 1 interval, 2 nowait.
static MODE: AtomicU8 = AtomicU8::new(0);
static INTERVAL_MS: AtomicU32 = AtomicU32::new(0);
static LAST_PRESENT: AtomicU64 = AtomicU64::new(0);
static PRESENTED: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static PRESENTED_LOADING: AtomicU64 = AtomicU64::new(0);
static PRESENT_TICKS: AtomicU64 = AtomicU64::new(0);

pub fn enabled() -> bool {
    MODE.load(Ordering::Relaxed) != 0
}

pub fn install() -> Result<Option<String>, String> {
    let Some(value) = super::var(VARIABLE) else {
        return Ok(None);
    };
    match value.as_str() {
        "0" => Ok(None),
        "nowait" => {
            MODE.store(2, Ordering::Relaxed);
            Ok(Some("no waiting in Present while loading".into()))
        }
        v => {
            let ms: u32 = v
                .parse()
                .map_err(|_| format!("{VARIABLE}={v}: expected milliseconds or nowait"))?;
            INTERVAL_MS.store(ms, Ordering::Relaxed);
            MODE.store(1, Ordering::Relaxed);
            Ok(Some(format!("one present per {ms} ms while loading")))
        }
    }
}

unsafe fn slot(object: usize, index: usize) -> usize {
    unsafe { *((*(object as *const usize)) as *const usize).add(index) }
}

/// Called from the `Present` hook before presenting. `Some` is the result to return instead of
/// presenting the frame as the game asked.
pub unsafe fn filter(device: usize, source: usize, dest: usize, window: usize, dirty: usize) -> Option<i32> {
    let mode = MODE.load(Ordering::Relaxed);
    if mode == 0 || !super::loading() {
        PRESENTED.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    let now = super::ticks();
    if mode == 1 {
        let elapsed_ms = super::ms(now.wrapping_sub(LAST_PRESENT.load(Ordering::Relaxed)));
        if elapsed_ms < INTERVAL_MS.load(Ordering::Relaxed) as f64 {
            SKIPPED.fetch_add(1, Ordering::Relaxed);
            return Some(0);
        }
        LAST_PRESENT.store(now, Ordering::Relaxed);
        PRESENTED.fetch_add(1, Ordering::Relaxed);
        PRESENTED_LOADING.fetch_add(1, Ordering::Relaxed);
        return None;
    }
    // nowait: the implicit swap chain's Present with D3DPRESENT_DONOTWAIT.
    unsafe {
        let mut chain = 0usize;
        let get: unsafe extern "system" fn(usize, u32, *mut usize) -> i32 =
            std::mem::transmute(slot(device, DEVICE_GET_SWAP_CHAIN));
        if get(device, 0, &mut chain) < 0 || chain == 0 {
            return None;
        }
        let present: unsafe extern "system" fn(usize, usize, usize, usize, usize, u32) -> i32 =
            std::mem::transmute(slot(chain, SWAP_CHAIN_PRESENT));
        let result = present(chain, source, dest, window, dirty, D3DPRESENT_DONOTWAIT);
        let release: unsafe extern "system" fn(usize) -> u32 = std::mem::transmute(slot(chain, UNKNOWN_RELEASE));
        release(chain);
        PRESENT_TICKS.fetch_add(super::ticks() - now, Ordering::Relaxed);
        if result == D3DERR_WASSTILLDRAWING {
            SKIPPED.fetch_add(1, Ordering::Relaxed);
            return Some(0);
        }
        PRESENTED.fetch_add(1, Ordering::Relaxed);
        PRESENTED_LOADING.fetch_add(1, Ordering::Relaxed);
        Some(result)
    }
}

pub fn report() -> Value {
    let mode = ["off", "interval", "nowait"][MODE.load(Ordering::Relaxed) as usize];
    json!({
        "mode": mode,
        "interval_ms": INTERVAL_MS.load(Ordering::Relaxed),
        "presented": PRESENTED.load(Ordering::Relaxed),
        "presented_while_loading": PRESENTED_LOADING.load(Ordering::Relaxed),
        "skipped": SKIPPED.load(Ordering::Relaxed),
        "nowait_present_ms": super::ms(PRESENT_TICKS.load(Ordering::Relaxed)),
    })
}

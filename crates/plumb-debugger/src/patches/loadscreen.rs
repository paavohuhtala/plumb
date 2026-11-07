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

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use serde_json::{Value, json};

const VARIABLE: &str = "PLUMB_PATCH_LOADSCREEN";
/// `call sub_eb90ab` (the timer read, `fastcall(timer) -> elapsed`) in the animation's update.
const CALL_SITE: usize = 0x0042_7588;
const CALL_BYTES: [u8; 5] = [0xe8, 0x1e, 0x1b, 0xa9, 0x00];
const TIMER_ELAPSED: usize = 0x00eb_90ab;

type TimerFn = unsafe extern "fastcall" fn(usize) -> u32;

static FACTOR: AtomicU32 = AtomicU32::new(0);
static READS: AtomicU64 = AtomicU64::new(0);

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
    FACTOR.store(factor, Ordering::Relaxed);
    let rel = (elapsed as TimerFn as usize).wrapping_sub(CALL_SITE + 5) as u32;
    let mut call = [0xe8, 0, 0, 0, 0];
    call[1..].copy_from_slice(&rel.to_le_bytes());
    unsafe { super::patch_code(CALL_SITE, &CALL_BYTES, &call)? };
    Ok(Some(format!("loading screen animation {factor}x")))
}

unsafe extern "fastcall" fn elapsed(timer: usize) -> u32 {
    let read: TimerFn = unsafe { std::mem::transmute(TIMER_ELAPSED) };
    READS.fetch_add(1, Ordering::Relaxed);
    unsafe { read(timer) }.saturating_mul(FACTOR.load(Ordering::Relaxed))
}

pub fn report() -> Value {
    json!({
        "factor": FACTOR.load(Ordering::Relaxed),
        "reads": READS.load(Ordering::Relaxed),
    })
}

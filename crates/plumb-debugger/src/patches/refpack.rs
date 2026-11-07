//! `PLUMB_PATCH_REFPACK=1`: the game's RefPack decoder (`0xEC7728`, byte-by-byte copies) replaced by
//! [`decode`](crate::decode). Its one caller, the DBPF resource read, guards it with SEH.
//!
//! `PLUMB_PATCH_REFPACK=verify` runs both on every stream instead: the game's into a scratch
//! buffer, the clone into the game's buffer, and counts the streams whose result, consumed count
//! or output differ. The first few differences are logged.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, AtomicU64, AtomicUsize, Ordering};

use minhook::MinHook;
use serde_json::{Value, json};

use crate::decode::decode;
use crate::detour::guarded;
use crate::log;

const VARIABLE: &str = "PLUMB_PATCH_REFPACK";
const DECODER: usize = 0x00ec_7728;
const DECODER_BYTES: [u8; 9] = [0x55, 0x8b, 0xec, 0x83, 0xec, 0x0c, 0x8b, 0x4d, 0x08];
const LOGGED_DIFFERENCES: u64 = 8;

type DecodeFn = unsafe extern "C" fn(*const u8, *mut u32, *mut u8, i32) -> i32;

/// 0 off, 1 replace, 2 verify.
static MODE: AtomicU8 = AtomicU8::new(0);
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static STREAMS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static FAILURES: AtomicU64 = AtomicU64::new(0);
static DIFFERENCES: AtomicU64 = AtomicU64::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);

pub fn enabled() -> bool {
    MODE.load(Ordering::Relaxed) != 0
}

pub fn install() -> Result<Option<String>, String> {
    let (mode, name) = match super::var(VARIABLE).as_deref() {
        None | Some("0") => return Ok(None),
        Some("verify") => (2, "verify against the game's decoder"),
        Some(_) => (1, "replaced"),
    };
    crate::game::expect_bytes("RefPack decoder", DECODER, &DECODER_BYTES)?;
    unsafe {
        let target = DECODER as *mut c_void;
        let original = MinHook::create_hook(target, hook as DecodeFn as *mut c_void)
            .map_err(|status| format!("create hook: {status:?}"))?;
        ORIGINAL.store(original as usize, Ordering::Relaxed);
        MODE.store(mode, Ordering::Relaxed);
        MinHook::enable_hook(target).map_err(|status| format!("enable hook: {status:?}"))?;
    }
    Ok(Some(name.into()))
}

unsafe extern "C" fn hook(src: *const u8, consumed: *mut u32, dst: *mut u8, capacity: i32) -> i32 {
    STREAMS.fetch_add(1, Ordering::Relaxed);
    let start = super::ticks();
    let result = guarded("refpack", None, || {
        Some(if MODE.load(Ordering::Relaxed) == 2 {
            unsafe { verify(src, consumed, dst, capacity) }
        } else {
            unsafe { decode(src, consumed, dst, capacity) }
        })
    })
    .unwrap_or_else(|| {
        let original: DecodeFn = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Relaxed)) };
        unsafe { original(src, consumed, dst, capacity) }
    });
    TICKS.fetch_add(super::ticks() - start, Ordering::Relaxed);
    if result < 0 {
        FAILURES.fetch_add(1, Ordering::Relaxed);
    } else {
        BYTES.fetch_add(result as u64, Ordering::Relaxed);
    }
    result
}

unsafe fn verify(src: *const u8, consumed: *mut u32, dst: *mut u8, capacity: i32) -> i32 {
    let original: DecodeFn = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Relaxed)) };
    let mut expected = vec![0u8; capacity.max(0) as usize];
    let mut expected_consumed = u32::MAX;
    let expected_result = unsafe { original(src, &mut expected_consumed, expected.as_mut_ptr(), capacity) };
    let mut actual_consumed = u32::MAX;
    let result = unsafe { decode(src, &mut actual_consumed, dst, capacity) };
    let written = if result < 0 {
        0
    } else {
        (result as usize).min(expected.len())
    };
    let actual = unsafe { std::slice::from_raw_parts(dst, written) };
    let first_difference = actual.iter().zip(&expected[..written]).position(|(a, b)| a != b);
    if result != expected_result || actual_consumed != expected_consumed || first_difference.is_some() {
        let n = DIFFERENCES.fetch_add(1, Ordering::Relaxed);
        if n < LOGGED_DIFFERENCES {
            log::line(format_args!(
                "refpack difference: result {result} vs {expected_result}, consumed {actual_consumed} vs \
                 {expected_consumed}, capacity {capacity}, first differing byte {first_difference:?}"
            ));
        }
    }
    if !consumed.is_null() && actual_consumed != u32::MAX {
        unsafe { *consumed = actual_consumed };
    }
    result
}

pub fn report() -> Value {
    let mode = ["off", "replaced", "verify"][MODE.load(Ordering::Relaxed) as usize];
    json!({
        "mode": mode,
        "streams": STREAMS.load(Ordering::Relaxed),
        "bytes": BYTES.load(Ordering::Relaxed),
        "failures": FAILURES.load(Ordering::Relaxed),
        "differences": DIFFERENCES.load(Ordering::Relaxed),
        "ms": super::ms(TICKS.load(Ordering::Relaxed)),
    })
}

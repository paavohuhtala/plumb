//! `PLUMB_PATCH_PREFETCH`: the prefetch pump's per-frame spin.
//!
//! `ResPrefetch_PumpFrame` (`0x7DB670`) delivers loaded resources from the head of its request
//! list. When the head isn't loaded and isn't in flight, it re-requests the pending keys and checks
//! the head again, until 10 ms of the frame have passed (`cmp eax, 0xA` after the elapsed-time call
//! at `0x7DB754`). Each re-request walks the resource manager's request list. The patch replaces
//! that elapsed-time call:
//!
//! - `onepass`: the frame ends once a re-request pass leaves the head unchanged, so it still
//!   delivers every head that is ready but re-requests at most once per frame.
//! - `budget:<ms>`: the 10 ms becomes `<ms>`.
//! - `count`: no change; counts frames, passes and lookups only.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use minhook::MinHook;
use serde_json::{Value, json};

const VARIABLE: &str = "PLUMB_PATCH_PREFETCH";
const PUMP: usize = 0x007d_b670;
const PUMP_BYTES: [u8; 7] = [0x6a, 0xff, 0x68, 0xd0, 0xf1, 0x15, 0x01];
/// `call sub_eb90ab` (elapsed milliseconds of the frame timer) and `cmp eax, 0xA`.
const BUDGET_CALL: usize = 0x007d_b754;
const BUDGET_CALL_BYTES: [u8; 8] = [0xe8, 0x52, 0xd9, 0x6d, 0x00, 0x83, 0xf8, 0x0a];
const ELAPSED_MS: usize = 0x00eb_90ab;
const BUDGET_MS: u32 = 10;
/// The pump's request list (a `std::list` sentinel pointer) in the prefetch object.
const REQUEST_LIST: usize = 0x138;

type PumpFn = unsafe extern "thiscall" fn(usize, usize) -> u32;
type ElapsedFn = unsafe extern "thiscall" fn(usize) -> u32;

/// 0 off, 1 onepass, 2 budget, 3 count.
static MODE: AtomicU8 = AtomicU8::new(0);
static BUDGET: AtomicU32 = AtomicU32::new(BUDGET_MS);
static ORIGINAL_PUMP: AtomicUsize = AtomicUsize::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static FRAME_TICKS: AtomicU64 = AtomicU64::new(0);
static CHECKS: AtomicU64 = AtomicU64::new(0);
static CUT: AtomicU64 = AtomicU64::new(0);
static FULL_BUDGET: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static IN_PUMP: Cell<bool> = const { Cell::new(false) };
    /// The head node at the last budget check of this frame; 0 at the start of a frame.
    static LAST_HEAD: Cell<usize> = const { Cell::new(0) };
}

pub fn enabled() -> bool {
    MODE.load(Ordering::Relaxed) != 0
}

/// Whether the calling thread is inside the prefetch pump.
pub fn in_pump() -> bool {
    IN_PUMP.with(Cell::get)
}

pub fn install() -> Result<Option<String>, String> {
    let Some(value) = super::var(VARIABLE) else {
        return Ok(None);
    };
    let (mode, name) = match value.as_str() {
        "onepass" => (1, "one re-request pass per frame".to_string()),
        "count" => (3, "counting only".to_string()),
        v => match v.strip_prefix("budget:").and_then(|ms| ms.parse::<u32>().ok()) {
            Some(ms) if (1..=255).contains(&ms) => {
                BUDGET.store(ms, Ordering::Relaxed);
                (2, format!("{ms} ms budget per frame"))
            }
            _ => return Err(format!("{VARIABLE}={v}: expected onepass, budget:<1-255> or count")),
        },
    };
    crate::game::expect_bytes("prefetch pump", PUMP, &PUMP_BYTES)?;
    crate::game::expect_bytes("prefetch budget check", BUDGET_CALL, &BUDGET_CALL_BYTES)?;
    unsafe {
        let target = PUMP as *mut c_void;
        let original = MinHook::create_hook(target, pump_hook as PumpFn as *mut c_void)
            .map_err(|status| format!("create pump hook: {status:?}"))?;
        ORIGINAL_PUMP.store(original as usize, Ordering::Relaxed);
        MODE.store(mode, Ordering::Relaxed);
        MinHook::enable_hook(target).map_err(|status| format!("enable pump hook: {status:?}"))?;
        let rel = (budget_stub as *const () as usize).wrapping_sub(BUDGET_CALL + 5) as u32;
        let mut call = [0xe8, 0, 0, 0, 0];
        call[1..].copy_from_slice(&rel.to_le_bytes());
        super::patch_code(BUDGET_CALL, &BUDGET_CALL_BYTES[..5], &call)?;
    }
    Ok(Some(name))
}

unsafe extern "thiscall" fn pump_hook(this: usize, arg: usize) -> u32 {
    let original: PumpFn = unsafe { std::mem::transmute(ORIGINAL_PUMP.load(Ordering::Relaxed)) };
    FRAMES.fetch_add(1, Ordering::Relaxed);
    IN_PUMP.with(|p| p.set(true));
    LAST_HEAD.with(|h| h.set(0));
    let start = super::ticks();
    let result = unsafe { original(this, arg) };
    FRAME_TICKS.fetch_add(super::ticks() - start, Ordering::Relaxed);
    IN_PUMP.with(|p| p.set(false));
    result
}

/// Replaces the elapsed-time call: `ecx` is the frame timer, `esi` the prefetch object. Returns
/// the elapsed time the pump compares with 10, so 10 or more ends the frame.
#[unsafe(naked)]
unsafe extern "C" fn budget_stub() {
    core::arch::naked_asm!(
        "push esi",
        "push ecx",
        "call {check}",
        "add esp, 8",
        "ret",
        check = sym budget_check,
    );
}

extern "C" fn budget_check(timer: usize, pump: usize) -> u32 {
    let elapsed_ms: ElapsedFn = unsafe { std::mem::transmute(ELAPSED_MS) };
    let elapsed = unsafe { elapsed_ms(timer) };
    CHECKS.fetch_add(1, Ordering::Relaxed);
    match MODE.load(Ordering::Relaxed) {
        1 => {
            if elapsed >= BUDGET_MS {
                FULL_BUDGET.fetch_add(1, Ordering::Relaxed);
                return elapsed;
            }
            // The list isn't empty here: the pump checks before each call.
            let head = unsafe { *(*((pump + REQUEST_LIST) as *const usize) as *const usize) };
            if LAST_HEAD.with(|h| h.replace(head)) == head {
                CUT.fetch_add(1, Ordering::Relaxed);
                return BUDGET_MS;
            }
            elapsed
        }
        2 => {
            if elapsed >= BUDGET.load(Ordering::Relaxed) {
                FULL_BUDGET.fetch_add(1, Ordering::Relaxed);
                BUDGET_MS
            } else {
                0
            }
        }
        _ => {
            if elapsed >= BUDGET_MS {
                FULL_BUDGET.fetch_add(1, Ordering::Relaxed);
            }
            elapsed
        }
    }
}

pub fn report() -> Value {
    let mode = ["off", "onepass", "budget", "count"][MODE.load(Ordering::Relaxed) as usize];
    json!({
        "mode": mode,
        "budget_ms": BUDGET.load(Ordering::Relaxed),
        "frames": FRAMES.load(Ordering::Relaxed),
        "pump_ms": super::ms(FRAME_TICKS.load(Ordering::Relaxed)),
        "checks": CHECKS.load(Ordering::Relaxed),
        "frames_at_budget": FULL_BUDGET.load(Ordering::Relaxed),
        "frames_cut": CUT.load(Ordering::Relaxed),
    })
}

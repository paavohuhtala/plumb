//! The step-function detour and the VM error exception handler.
//!
//! VM errors are C++ exceptions thrown inside the original step function. They unwind through
//! `step_hook` into the game's catch, so the hook uses the `-unwind` ABI and holds nothing with
//! a destructor across the call. Our own code never unwinds into the game: panics are caught and
//! turn the hooks into pass-throughs.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use minhook::MinHook;
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::game::{self, Frame};
use crate::log;
use crate::throttle::{Throttle, Verdict};

type StepFn = unsafe extern "thiscall-unwind" fn(thread: usize, frame: usize, arg: i32) -> i32;

static ORIGINAL_STEP: AtomicUsize = AtomicUsize::new(0);
static DISABLED: AtomicBool = AtomicBool::new(false);

static NODES: AtomicU32 = AtomicU32::new(0);
static NODES_AT_LAST_STATS: AtomicU32 = AtomicU32::new(0);
static VM_ERRORS: AtomicU32 = AtomicU32::new(0);
/// The OS thread that ran the first node, and how often another one ran a node.
static SIM_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static OTHER_THREAD_NODES: AtomicU32 = AtomicU32::new(0);
static OTHER_THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// The VM thread of the node running now, for the exception handler.
static CURRENT_THREAD: AtomicUsize = AtomicUsize::new(0);
static SAMPLES_LEFT: AtomicU32 = AtomicU32::new(0);
/// VM error lines: a run of the same error is logged once, and at most 20 per statistics line.
static VM_ERROR_LINES: Throttle = Throttle::new(20);

const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

unsafe extern "C" {
    fn plumb_step_guarded(step: usize, thread: usize, frame: usize, arg: i32, code: *mut i32) -> i32;
}
const MSVC_CPP_EXCEPTION: u32 = 0xE06D_7363;
const MSVC_CPP_MAGIC: usize = 0x1993_0520;

pub fn install() -> Result<(), String> {
    unsafe {
        let original = MinHook::create_hook(game::STEP_THREAD as *mut c_void, step_hook as StepFn as *mut c_void)
            .map_err(|status| format!("create step hook: {status:?}"))?;
        ORIGINAL_STEP.store(original as usize, Ordering::Relaxed);
        if AddVectoredExceptionHandler(1, Some(vm_error_handler)).is_null() {
            return Err("AddVectoredExceptionHandler failed".into());
        }
        MinHook::enable_hook(game::STEP_THREAD as *mut c_void).map_err(|status| format!("enable step hook: {status:?}"))
    }
}

pub fn request_samples(count: u32) {
    log::line(format_args!("sampling the next {count} nodes"));
    SAMPLES_LEFT.store(count, Ordering::Relaxed);
}

pub fn log_stats(elapsed: Duration) {
    let nodes = NODES.load(Ordering::Relaxed);
    let delta = nodes.wrapping_sub(NODES_AT_LAST_STATS.swap(nodes, Ordering::Relaxed));
    let unlogged = VM_ERROR_LINES.end_interval();
    if delta == 0 && unlogged == Default::default() && !DISABLED.load(Ordering::Relaxed) {
        return;
    }
    let mut errors = String::new();
    if unlogged.repeats > 0 {
        errors.push_str(&format!(
            "; the last VM error logged repeated {} more times",
            unlogged.repeats
        ));
    }
    if unlogged.suppressed > 0 {
        errors.push_str(&format!("; {} more VM errors not logged", unlogged.suppressed));
    }
    log::line(format_args!(
        "{delta} nodes in {:.1}s ({:.0}/s); VM errors {}{errors}; sim thread {}; nodes on other threads {} (last {}){}",
        elapsed.as_secs_f32(),
        delta as f32 / elapsed.as_secs_f32(),
        VM_ERRORS.load(Ordering::Relaxed),
        SIM_THREAD_ID.load(Ordering::Relaxed),
        OTHER_THREAD_NODES.load(Ordering::Relaxed),
        OTHER_THREAD_ID.load(Ordering::Relaxed),
        if DISABLED.load(Ordering::Relaxed) {
            "; DISABLED after a panic"
        } else {
            ""
        },
    ));
}

unsafe extern "thiscall-unwind" fn step_hook(thread: usize, frame: usize, arg: i32) -> i32 {
    let sampled = before_step(thread, frame);
    let original = ORIGINAL_STEP.load(Ordering::Relaxed);
    let result = if crate::testing::is_timed_step(thread) {
        // A timed test's errors are caught here, so they never reach the game's tick loop.
        let mut code = -1;
        let result = unsafe { plumb_step_guarded(original, thread, frame, arg, &mut code) };
        if code != -1 {
            guarded(|| crate::testing::on_timed_error(code));
        }
        result
    } else {
        let original: StepFn = unsafe { std::mem::transmute(original) };
        unsafe { original(thread, frame, arg) }
    };
    if sampled {
        guarded(|| log::line(format_args!("  -> {result}")));
    }
    result
}

/// Bookkeeping before a node runs. Returns whether this node is sampled.
fn before_step(thread: usize, frame: usize) -> bool {
    if DISABLED.load(Ordering::Relaxed) {
        return false;
    }
    NODES.fetch_add(1, Ordering::Relaxed);
    CURRENT_THREAD.store(thread, Ordering::Relaxed);
    guarded(|| crate::testing::on_step(thread, frame));

    let os_thread = unsafe { GetCurrentThreadId() };
    let sim_thread = SIM_THREAD_ID.load(Ordering::Relaxed);
    if sim_thread != os_thread {
        if sim_thread == 0 {
            SIM_THREAD_ID.store(os_thread, Ordering::Relaxed);
            guarded(|| log::line(format_args!("first node on OS thread {os_thread}")));
        } else {
            OTHER_THREAD_NODES.fetch_add(1, Ordering::Relaxed);
            OTHER_THREAD_ID.store(os_thread, Ordering::Relaxed);
        }
    }

    if SAMPLES_LEFT.load(Ordering::Relaxed) == 0 {
        return false;
    }
    SAMPLES_LEFT.fetch_sub(1, Ordering::Relaxed);
    guarded(|| {
        let depth = game::thread_depth(thread).unwrap_or(0);
        match Frame::read(frame) {
            Some(frame) => log::line(format_args!("thread {thread:#x} depth {depth} {frame}")),
            None => log::line(format_args!(
                "thread {thread:#x} depth {depth} frame {frame:#x} unreadable"
            )),
        }
    });
    true
}

unsafe extern "system" fn vm_error_handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    let record = unsafe { &*(*info).ExceptionRecord };
    if record.ExceptionCode as u32 != MSVC_CPP_EXCEPTION
        || record.NumberParameters < 3
        || record.ExceptionInformation[0] != MSVC_CPP_MAGIC
        || record.ExceptionInformation[2] != game::VM_ERROR_THROW_INFO
    {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let object = record.ExceptionInformation[1];
    guarded(|| {
        VM_ERRORS.fetch_add(1, Ordering::Relaxed);
        let mut code = [0u8; 4];
        let code = if game::read_bytes(object, &mut code) {
            u32::from_le_bytes(code) & 0xffff
        } else {
            0
        };
        let thread = CURRENT_THREAD.load(Ordering::Relaxed);
        let depth = game::thread_depth(thread).unwrap_or(0);
        let top = game::thread_top_frame(thread).and_then(Frame::read);
        crate::testing::on_vm_error(thread, code, top.as_ref());
        let (tree, node) = top.as_ref().map_or((0, 0), |f| (f.tree, f.node));
        let key = (code as u64) << 48 | (tree as u64) << 32 | (node as u64) << 16 | (thread as u64 >> 2 & 0xffff);
        let Verdict::Write { previous_repeats } = VM_ERROR_LINES.check(key) else {
            return;
        };
        if previous_repeats > 0 {
            log::try_line(format_args!(
                "the VM error before repeated {previous_repeats} more times"
            ));
        }
        match top {
            Some(frame) => log::try_line(format_args!(
                "VM error {code} on OS thread {}: thread {thread:#x} depth {depth} {frame}",
                unsafe { GetCurrentThreadId() }
            )),
            None => log::try_line(format_args!(
                "VM error {code}: thread {thread:#x} has no readable top frame"
            )),
        }
    });
    EXCEPTION_CONTINUE_SEARCH
}

/// Runs plugin code that must not unwind into the game.
fn guarded(f: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        DISABLED.store(true, Ordering::Relaxed);
    }
}

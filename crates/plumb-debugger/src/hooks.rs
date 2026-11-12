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
use plumb_debugger_protocol::{ErrorSnapshot, StepOutcome};
use windows_sys::Win32::System::Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::errors::{self, KEPT_HISTORY};
use crate::game::{self, Frame, ProcessMemory};
use crate::history::{self, Ticket};
use crate::log;
use crate::snapshot;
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
/// The last nodes of each thread, when history is on.
pub static HISTORY: history::Shared = history::Shared::new();
/// The game state the history was kept in.
static HISTORY_STATE: AtomicU32 = AtomicU32::new(0);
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
        "{delta} nodes in {:.1}s ({:.0}/s); VM errors {}{errors}; sim thread {}; nodes on other threads {} (last {}); history {}{}",
        elapsed.as_secs_f32(),
        delta as f32 / elapsed.as_secs_f32(),
        VM_ERRORS.load(Ordering::Relaxed),
        SIM_THREAD_ID.load(Ordering::Relaxed),
        OTHER_THREAD_NODES.load(Ordering::Relaxed),
        OTHER_THREAD_ID.load(Ordering::Relaxed),
        HISTORY.entries(),
        if DISABLED.load(Ordering::Relaxed) {
            "; DISABLED after a panic"
        } else {
            ""
        },
    ));
}

unsafe extern "thiscall-unwind" fn step_hook(thread: usize, frame: usize, arg: i32) -> i32 {
    // A synchronous run nests steps of another thread inside this one; the VM error handler
    // must see this thread again once they return.
    let previous = CURRENT_THREAD.load(Ordering::Relaxed);
    let Before { sampled, ticket } = before_step(thread, frame);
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
    CURRENT_THREAD.store(previous, Ordering::Relaxed);
    if let Some(ticket) = ticket {
        guarded(|| complete_step(ticket, thread, result));
    }
    if sampled {
        guarded(|| log::line(format_args!("  -> {result}")));
    }
    result
}

/// Finishes a node's history entry with what the step function returned (0 done, 1 yielded, 2
/// invalid primitive result) and, for a finished node, the thread's last result byte.
fn complete_step(ticket: Ticket, thread: usize, step: i32) {
    let outcome = match step {
        0 => StepOutcome::Done,
        1 => StepOutcome::Yielded,
        _ => StepOutcome::Invalid,
    };
    let result = (outcome == StepOutcome::Done)
        .then(|| game::thread_last_result(thread))
        .flatten();
    HISTORY.complete(ticket, outcome, result);
}

/// What `before_step` leaves for after the node.
struct Before {
    /// Whether the node is logged.
    sampled: bool,
    /// The node's history entry, to finish once it returns.
    ticket: Option<Ticket>,
}

/// Bookkeeping before a node runs.
fn before_step(thread: usize, frame: usize) -> Before {
    let none = Before {
        sampled: false,
        ticket: None,
    };
    if DISABLED.load(Ordering::Relaxed) {
        return none;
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

    // Only the simulation thread's nodes have history: they are the ones that run in order.
    let mut ticket = None;
    if HISTORY.entries() != 0 && os_thread == SIM_THREAD_ID.load(Ordering::Relaxed) {
        guarded(|| {
            if let Some((tree, node)) = game::frame_position(frame) {
                let depth = game::thread_depth(thread).unwrap_or(0);
                ticket = HISTORY.record(thread, tree, node, depth);
            }
        });
    }

    if SAMPLES_LEFT.load(Ordering::Relaxed) == 0 {
        return Before { sampled: false, ticket };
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
    Before { sampled: true, ticket }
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
        keep_snapshot(code as u16, thread, depth, top.as_ref());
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

/// Keeps a snapshot of the thread that threw, unless the error repeats the newest one or snapshots
/// are off. Runs inside the exception handler, on the throwing thread, before any catch.
fn keep_snapshot(code: u16, thread: usize, depth: u32, top: Option<&Frame>) {
    if !crate::config::get().debugger.errors || thread == 0 {
        return;
    }
    let thread_id = thread as u32;
    let top_position = top.map(|f| (f.tree, f.node));
    if errors::STORE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .note_repeat(code, thread_id, top_position)
    {
        return;
    }
    let captured = snapshot::capture(&ProcessMemory, thread_id);
    // The history belongs to the simulation thread, which is the one that threw if it ran a node.
    let on_sim_thread = unsafe { GetCurrentThreadId() } == SIM_THREAD_ID.load(Ordering::Relaxed);
    let history = if on_sim_thread {
        HISTORY.snapshot(thread, KEPT_HISTORY)
    } else {
        Vec::new()
    };
    let at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    errors::STORE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(ErrorSnapshot {
            seq: 0,
            code,
            repeats: 0,
            at_ms,
            game_state: crate::main_thread::state(),
            in_test: crate::testing::in_test(),
            thread: thread_id,
            depth: captured.depth.max(depth),
            iterations: captured.iterations,
            temps: captured.temps,
            frames: captured.frames,
            frames_truncated: captured.frames_truncated,
            history,
        });
}

/// Called on the main thread on every pump: a change of game state may free the VM threads the
/// history knows by address, so it starts over.
pub fn on_pump(state: u32) {
    if HISTORY_STATE.swap(state, Ordering::Relaxed) != state {
        HISTORY.clear();
    }
}

/// Runs plugin code that must not unwind into the game.
fn guarded(f: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(f)).is_err() {
        DISABLED.store(true, Ordering::Relaxed);
    }
}

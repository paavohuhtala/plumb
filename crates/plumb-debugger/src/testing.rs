//! In-game tests (`docs/in-game-tests.md`): runs a tree to completion on a lot object, collects
//! the values its checks report, and catches a VM error instead of letting the game handle it.
//!
//! A test runs from the main-thread pump, between frames, so it also runs while the game is
//! paused. It uses the same engine entry as Run Tree by Name's immediate modes. Afterwards the
//! object's thread is put back as it was: its temps, and after an error its frame stack and the
//! run's bookkeeping, which the error skipped.
//!
//! A timed test is pushed onto an object's thread instead and runs with the clock, a node per
//! interpreter step, until it returns. Below it the plugin pushes the host tree, whose next node
//! tells the test's exit. Its steps run through a C++ catch, so a VM error stops the test without
//! reaching the game.
//!
//! The object table and a timed test's thread belong to the lot, so they are forgotten when the
//! game state changes, and the requests work only on a lot. Before the plugin writes to an
//! object's thread after a test, it checks that the object with that ID is still the same one,
//! with the same definition GUID.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use serde::Serialize;

use crate::game::{self, Frame, expect_bytes};

/// Test trees report through this global tree: `(check, actual, expected)`.
pub const REPORT_TREE: u16 = 0x0fff;
/// The timed-test host tree: node 0 takes the pushed test's exit, to node 1 (true) or 2 (false).
pub const HOST_TREE: u16 = 0x0ffd;
/// Run before a timed test is pushed: a Sleep of 0 ticks, which resets the object's sleep counter.
/// The pushed tree's first Sleep would otherwise read the interrupted sleep's counter and end at once.
pub const RESET_SLEEP_TREE: u16 = 0x0ffb;
/// The game state of a loaded lot.
const STATE_LOT: u32 = 0x0bea_28c2;
/// The largest object ID searched when no object is named.
const MAX_OBJECT_ID: usize = 4096;

/// Runs a tree to completion on a thread and returns its exit:
/// `thiscall(thread, tree table, stack object, tree, Me, 4, args, 0, 0) -> bool`.
const RUN_TREE_NOW: usize = 0x008c_84e0;
const RUN_TREE_NOW_BYTES: [u8; 10] = [0x8b, 0x44, 0x24, 0x20, 0x8b, 0x54, 0x24, 0x18, 0x53, 0x56];
/// Pushes a tree onto a thread as a call: `thiscall(thread, tree table, args, tree, 0, Me,
/// stack object, kind) -> bool`. Kind 1 is a pushed call (3 is Reset's main, 4 a synchronous run).
const PUSH_FRAME: usize = 0x0092_a360;
const PUSH_FRAME_BYTES: [u8; 10] = [0x55, 0x8b, 0xec, 0x6a, 0xff, 0x68, 0x88, 0x26, 0x17, 0x01];
/// Slot 0x34 of every VM thread's vtable is the step function. An object's thread is at
/// object + 4; each object class has its own vtables.
const THREAD_STEP: usize = 0x34;
/// Set while a synchronous run is in progress; the run saves and restores it.
const SYNC_RUN_FLAG: usize = 0x0140_b8d0;
/// Where the synchronous run (`vm_RunTreeToCompletion`) saves and clears the flag:
/// `mov al, [flag]; mov byte [flag], 0`.
const SYNC_RUN_FLAG_SITE: usize = 0x0092_9beb;
const SYNC_RUN_FLAG_SITE_BYTES: [u8; 12] = [0xa0, 0xd0, 0xb8, 0x40, 0x01, 0xc6, 0x05, 0xd0, 0xb8, 0x40, 0x01, 0x00];
const _: () = assert!(
    u32::from_le_bytes([
        SYNC_RUN_FLAG_SITE_BYTES[1],
        SYNC_RUN_FLAG_SITE_BYTES[2],
        SYNC_RUN_FLAG_SITE_BYTES[3],
        SYNC_RUN_FLAG_SITE_BYTES[4]
    ]) == SYNC_RUN_FLAG as u32
);

// Object layout.
const OBJECT_TABLE: usize = 0x1b8;
const OBJECT_ID: usize = 0x1c0;
const OBJECT_TREE_TABLE: usize = 0x164;
const OBJECT_TABLE_BEGIN: usize = 0x1060;
const OBJECT_TABLE_END: usize = 0x1064;
const ENTRY_OBJECT: usize = 0x460;
const TREE_TABLE_OWNER_GUID: usize = 0x98;

// Thread layout (the thread is at object + 4).
const THREAD_ITERATIONS: usize = 0x0c;
const THREAD_FRAME_STACK: usize = 0x18;
const THREAD_TEMPS: usize = 0x30;
const THREAD_PENDING_ERROR: usize = 0x34;
const THREAD_SYNC_ARG: usize = 0x36;
const THREAD_SYNC_DEPTH: usize = 0x38;
const THREAD_SIMULATOR: usize = 0x3c;
const THREAD_GLOBALS: usize = 0x40;
const THREAD_CLOCK_LOCK: usize = 0x48;
const THREAD_AFTER_POP: usize = 0x24;
const FRAME_STACK_POP: usize = 0x18;
const FRAME_STACK_COUNT: usize = 0x28;
const LOCK_GET: usize = 0x58;
const LOCK_SET: usize = 0x5c;

/// The lot's object table, as last seen by the step hook since the game state last changed.
static TABLE: AtomicUsize = AtomicUsize::new(0);
/// The game state as of the last pump.
static STATE: AtomicU32 = AtomicU32::new(0);
/// Set when a change of game state dropped a timed test, until `timed_status` reports it.
static DROPPED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static REPORTS: Mutex<Vec<Report>> = Mutex::new(Vec::new());
/// The first VM error raised during the test, as `valid << 48 | code << 32 | tree << 16 | node`.
static FIRST_ERROR: AtomicU64 = AtomicU64::new(0);
/// The thread of the timed test in progress, or 0.
static TIMED_THREAD: AtomicUsize = AtomicUsize::new(0);
static TIMED: Mutex<Option<Timed>> = Mutex::new(None);

unsafe extern "C" {
    fn plumb_run_tree_guarded(
        run_tree_now: usize,
        thread: usize,
        table: usize,
        stack_object: u32,
        tree: u32,
        me: u32,
        args: *const u16,
        result: *mut u8,
    ) -> i32;
}

pub fn verify() -> Result<(), String> {
    expect_bytes("run tree now", RUN_TREE_NOW, &RUN_TREE_NOW_BYTES)?;
    expect_bytes("push frame", PUSH_FRAME, &PUSH_FRAME_BYTES)?;
    expect_bytes("synchronous run flag", SYNC_RUN_FLAG_SITE, &SYNC_RUN_FLAG_SITE_BYTES)
}

/// Whether `thread` looks like a VM thread: its vtable's step slot is the step function.
unsafe fn is_thread(thread: usize) -> bool {
    let mut vtable = [0u8; 4];
    if thread == 0 || !game::read_bytes(thread, &mut vtable) {
        return false;
    }
    let mut step = [0u8; 4];
    game::read_bytes(u32::from_le_bytes(vtable) as usize + THREAD_STEP, &mut step)
        && u32::from_le_bytes(step) as usize == game::STEP_THREAD
}

#[derive(Serialize, Clone)]
pub struct Report {
    pub check: i16,
    pub actual: i16,
    pub expected: i16,
}

#[derive(Serialize)]
pub struct Object {
    pub id: u16,
    pub guid: u32,
}

#[derive(Serialize)]
pub struct VmError {
    pub code: i32,
    pub tree: u16,
    pub node: u16,
}

#[derive(Serialize)]
pub struct Outcome {
    /// `true` or `false` (the tree's exit) or `error`.
    pub result: &'static str,
    pub me: u16,
    pub reports: Vec<Report>,
    pub error: Option<VmError>,
}

unsafe fn slot(object: usize, offset: usize) -> usize {
    unsafe { *((*(object as *const usize)) as *const usize).add(offset / 4) }
}

unsafe fn call0(object: usize, offset: usize) -> usize {
    type Method0 = unsafe extern "thiscall" fn(usize) -> usize;
    unsafe { std::mem::transmute::<usize, Method0>(slot(object, offset))(object) }
}

unsafe fn read<T: Copy>(address: usize) -> T {
    unsafe { (address as *const T).read_unaligned() }
}

unsafe fn write<T: Copy>(address: usize, value: T) {
    unsafe { (address as *mut T).write_unaligned(value) }
}

/// Called by the message pump on the main thread, before any request runs. A change of game state
/// forgets the object table and drops a timed test without touching its thread, which may be gone.
pub fn on_pump(state: u32) {
    if STATE.swap(state, Ordering::Relaxed) == state {
        return;
    }
    TABLE.store(0, Ordering::Relaxed);
    if TIMED.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        TIMED_THREAD.store(0, Ordering::Relaxed);
        DROPPED.store(true, Ordering::Relaxed);
        crate::log::line(format_args!(
            "timed test dropped: the game state changed to {state:#010x}"
        ));
    }
}

/// Whether a test is running: a synchronous one, or a timed one with a thread.
pub fn in_test() -> bool {
    ACTIVE.load(Ordering::Relaxed) || TIMED_THREAD.load(Ordering::Relaxed) != 0
}

fn on_lot() -> Result<(), String> {
    if STATE.load(Ordering::Relaxed) != STATE_LOT {
        return Err("the game isn't on a lot".into());
    }
    Ok(())
}

/// Whether the object with ID `me` is still `object`, with definition GUID `guid`. Main thread.
fn still(object: usize, me: u16, guid_was: u32) -> bool {
    on_lot().is_ok() && unsafe { self::object(me) } == Some(object) && unsafe { guid(object) } == guid_was
}

/// Called by the step hook for every node: remembers the object table and collects reports.
/// `thread` and `frame` are the game's own, valid for the call.
pub fn on_step(thread: usize, frame: usize) {
    unsafe {
        if slot(thread, THREAD_STEP) == game::STEP_THREAD {
            TABLE.store(read::<usize>(thread - 4 + OBJECT_TABLE), Ordering::Relaxed);
        }
    }
    if is_timed_step(thread) {
        on_timed_step(frame);
        return;
    }
    if ACTIVE.load(Ordering::Relaxed)
        && let Some(frame) = Frame::read(frame)
        && frame.tree == REPORT_TREE
        && frame.node == 0
        && frame.params.len() >= 3
    {
        REPORTS.lock().unwrap_or_else(|e| e.into_inner()).push(Report {
            check: frame.params[0] as i16,
            actual: frame.params[1] as i16,
            expected: frame.params[2] as i16,
        });
    }
}

/// Called by the exception handler for every VM error, with the top frame of the thread running.
pub fn on_vm_error(thread: usize, code: u32, top: Option<&Frame>) {
    if is_timed_step(thread) {
        let mut timed = TIMED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(timed) = timed.as_mut()
            && timed.error.is_none()
        {
            let (tree, node) = top.map_or((0, 0), |f| (f.tree, f.node));
            timed.error = Some(VmError {
                code: code as i32,
                tree,
                node,
            });
        }
        return;
    }
    if ACTIVE.load(Ordering::Relaxed) {
        let (tree, node) = top.map_or((0, 0), |f| (f.tree, f.node));
        let packed = 1 << 48 | (code as u64 & 0xffff) << 32 | (tree as u64) << 16 | node as u64;
        let _ = FIRST_ERROR.compare_exchange(0, packed, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// The object with this ID, if it exists. Main thread.
unsafe fn object(id: u16) -> Option<usize> {
    let table = TABLE.load(Ordering::Relaxed);
    if table == 0 || id == 0 {
        return None;
    }
    unsafe {
        let begin = read::<usize>(table + OBJECT_TABLE_BEGIN);
        let end = read::<usize>(table + OBJECT_TABLE_END);
        let index = id as usize - 1;
        if begin == 0 || index >= end.saturating_sub(begin) / 4 {
            return None;
        }
        let entry = read::<usize>(begin + index * 4);
        if entry == 0 {
            return None;
        }
        let object = call0(entry, ENTRY_OBJECT);
        (object != 0).then_some(object)
    }
}

unsafe fn guid(object: usize) -> u32 {
    unsafe {
        let table = call0(object, OBJECT_TREE_TABLE);
        if table == 0 {
            0
        } else {
            call0(table, TREE_TABLE_OWNER_GUID) as u32
        }
    }
}

/// The object with ID `me`, else the first one with definition GUID `guid_filter`, else the first.
fn find(me: Option<u16>, guid_filter: Option<u32>) -> Result<usize, String> {
    match me {
        Some(id) => unsafe { object(id) }.ok_or(format!("no object {id}")),
        None => (1..=MAX_OBJECT_ID as u16)
            .filter_map(|id| unsafe { object(id) })
            .find(|&object| guid_filter.is_none_or(|g| unsafe { guid(object) } == g))
            .ok_or_else(|| "no matching object on the lot".into()),
    }
}

/// The lot's objects. Main thread.
pub fn objects() -> Result<Vec<Object>, String> {
    on_lot()?;
    if TABLE.load(Ordering::Relaxed) == 0 {
        return Err("no lot objects seen yet; load a lot and let it run a moment".into());
    }
    let mut found = Vec::new();
    for id in 1..=MAX_OBJECT_ID as u16 {
        if let Some(object) = unsafe { object(id) } {
            found.push(Object {
                id,
                guid: unsafe { guid(object) },
            });
        }
    }
    Ok(found)
}

/// Runs a tree to completion on an object (the first one with `guid` when given, else the first
/// object), with `args` as its parameters. Main thread.
pub fn run(tree: u16, me: Option<u16>, guid_filter: Option<u32>, args: [u16; 8]) -> Result<Outcome, String> {
    on_lot()?;
    let object = find(me, guid_filter)?;
    unsafe {
        let me = read::<u16>(object + OBJECT_ID);
        let guid_was = guid(object);
        let thread = object + 4;
        if !is_thread(thread) {
            return Err(format!("object {me} has no VM thread"));
        }
        if read::<u16>(thread + THREAD_PENDING_ERROR) != 0 {
            return Err(format!("object {me} has a pending VM error"));
        }
        let table = call0(object, OBJECT_TREE_TABLE);
        let temps_at = read::<usize>(thread + THREAD_TEMPS);
        let temps: [u16; 8] = read(temps_at);
        let saved = Saved::take(thread);

        REPORTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        FIRST_ERROR.store(0, Ordering::Relaxed);
        ACTIVE.store(true, Ordering::Relaxed);
        let mut exit = 0u8;
        let code = plumb_run_tree_guarded(
            RUN_TREE_NOW,
            thread,
            table,
            0,
            tree as u32,
            me as u32,
            args.as_ptr(),
            &mut exit,
        );
        ACTIVE.store(false, Ordering::Relaxed);
        let reports = std::mem::take(&mut *REPORTS.lock().unwrap_or_else(|e| e.into_inner()));

        // A VM error either unwinds out of the run (`code`) or is caught inside it, which leaves the
        // code on the thread as its pending error; the exception handler saw it either way.
        let pending = read::<u16>(thread + THREAD_PENDING_ERROR);
        let first = FIRST_ERROR.load(Ordering::Relaxed);
        let error = (code != -1 || pending != 0 || first != 0).then(|| {
            let code = match (code, pending, first) {
                (code, _, _) if code != -1 => code,
                (_, pending, _) if pending != 0 => pending as i32,
                (_, _, first) => (first >> 32 & 0xffff) as i32,
            };
            let (tree, node) = if first != 0 {
                ((first >> 16) as u16, first as u16)
            } else {
                game::thread_top_frame(thread)
                    .and_then(Frame::read)
                    .map_or((0, 0), |f| (f.tree, f.node))
            };
            VmError { code, tree, node }
        });
        // The tree may have deleted its object.
        if !still(object, me, guid_was) {
            return Err(format!(
                "object {me} is gone after the test; its thread wasn't restored"
            ));
        }
        if error.is_some() {
            saved.restore(thread);
        }
        write(temps_at, temps);
        Ok(Outcome {
            result: match (&error, exit) {
                (Some(_), _) => "error",
                (None, 0) => "false",
                (None, _) => "true",
            },
            me,
            reports,
            error,
        })
    }
}

/// The thread state a synchronous run changes and restores on its normal exit.
struct Saved {
    depth: usize,
    iterations: u32,
    sync_arg: u16,
    sync_depth: u32,
    sync_flag: u8,
    lock: usize,
}

impl Saved {
    unsafe fn take(thread: usize) -> Saved {
        unsafe {
            Saved {
                depth: call0(thread + THREAD_FRAME_STACK, FRAME_STACK_COUNT),
                iterations: read(thread + THREAD_ITERATIONS),
                sync_arg: read(thread + THREAD_SYNC_ARG),
                sync_depth: read(thread + THREAD_SYNC_DEPTH),
                sync_flag: read(SYNC_RUN_FLAG),
                lock: call0(read::<usize>(thread + THREAD_CLOCK_LOCK), LOCK_GET),
            }
        }
    }

    /// Pops the frames the run left behind and puts the bookkeeping back.
    unsafe fn restore(&self, thread: usize) {
        type Pop = unsafe extern "thiscall" fn(usize, usize, usize) -> usize;
        type Set = unsafe extern "thiscall" fn(usize, usize) -> usize;
        unsafe {
            let stack = thread + THREAD_FRAME_STACK;
            let mut popped = false;
            while call0(stack, FRAME_STACK_COUNT) > self.depth {
                let pop: Pop = std::mem::transmute(slot(stack, FRAME_STACK_POP));
                pop(stack, read(thread + THREAD_GLOBALS), read(thread + THREAD_SIMULATOR));
                popped = true;
            }
            if popped {
                call0(thread, THREAD_AFTER_POP);
            }
            write(thread + THREAD_ITERATIONS, self.iterations);
            write(thread + THREAD_SYNC_ARG, self.sync_arg);
            write(thread + THREAD_SYNC_DEPTH, self.sync_depth);
            write(SYNC_RUN_FLAG, self.sync_flag);
            write::<u16>(thread + THREAD_PENDING_ERROR, 0);
            let lock = read::<usize>(thread + THREAD_CLOCK_LOCK);
            let set: Set = std::mem::transmute(slot(lock, LOCK_SET));
            set(lock, self.lock);
        }
    }
}

/// A timed test in progress.
struct Timed {
    object: usize,
    thread: usize,
    me: u16,
    guid: u32,
    temps_at: usize,
    temps: [u16; 8],
    saved: Saved,
    reports: Vec<Report>,
    /// The test's exit, once the host tree has taken it.
    exit: Option<bool>,
    error: Option<VmError>,
}

#[derive(Serialize)]
pub struct TimedStatus {
    /// `running`; then `true`, `false`, `error` or `aborted`, once the test is over and cleaned up.
    pub result: &'static str,
    pub me: u16,
    pub reports: Vec<Report>,
    pub error: Option<VmError>,
}

/// Whether a step on `thread` belongs to the timed test: its thread, and not a synchronous run
/// the plugin started on it between frames.
pub fn is_timed_step(thread: usize) -> bool {
    thread != 0 && TIMED_THREAD.load(Ordering::Relaxed) == thread && !ACTIVE.load(Ordering::Relaxed)
}

fn on_timed_step(frame: usize) {
    let Some(frame) = Frame::read(frame) else { return };
    let mut timed = TIMED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(timed) = timed.as_mut() else { return };
    if timed.exit.is_some() || timed.error.is_some() {
        return;
    }
    if frame.tree == REPORT_TREE && frame.node == 0 && frame.params.len() >= 3 {
        timed.reports.push(Report {
            check: frame.params[0] as i16,
            actual: frame.params[1] as i16,
            expected: frame.params[2] as i16,
        });
    } else if frame.tree == HOST_TREE && (frame.node == 1 || frame.node == 2) {
        timed.exit = Some(frame.node == 1);
    }
}

/// Called by the step hook when a timed test's step raised `code` (-2 for another exception). The
/// exception handler has usually recorded the error with its tree and node already.
pub fn on_timed_error(code: i32) {
    let mut timed = TIMED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(timed) = timed.as_mut()
        && timed.error.is_none()
    {
        timed.error = Some(VmError { code, tree: 0, node: 0 });
    }
}

/// Pushes the host tree and then `tree` onto an object's thread, to run with the clock. Main thread.
pub fn push(tree: u16, kind: u32, me: Option<u16>, guid_filter: Option<u32>, args: [u16; 8]) -> Result<u16, String> {
    on_lot()?;
    if TIMED_THREAD.load(Ordering::Relaxed) != 0 {
        return Err("a timed test is already running".into());
    }
    let object = find(me, guid_filter)?;
    type Push = unsafe extern "thiscall" fn(usize, usize, *const u16, u32, u32, u32, u32, u32) -> u8;
    unsafe {
        let me = read::<u16>(object + OBJECT_ID);
        let thread = object + 4;
        if !is_thread(thread) {
            return Err(format!("object {me} has no VM thread"));
        }
        if read::<u16>(thread + THREAD_PENDING_ERROR) != 0 {
            return Err(format!("object {me} has a pending VM error"));
        }
        let table = call0(object, OBJECT_TREE_TABLE);
        let temps_at = read::<usize>(thread + THREAD_TEMPS);
        let timed = Timed {
            object,
            thread,
            me,
            guid: guid(object),
            temps_at,
            temps: read(temps_at),
            saved: Saved::take(thread),
            reports: Vec::new(),
            exit: None,
            error: None,
        };
        let none = [0u16; 8];
        let mut exit = 0u8;
        let code = plumb_run_tree_guarded(
            RUN_TREE_NOW,
            thread,
            table,
            0,
            RESET_SLEEP_TREE as u32,
            me as u32,
            none.as_ptr(),
            &mut exit,
        );
        if code != -1 || exit == 0 || read::<u16>(thread + THREAD_PENDING_ERROR) != 0 {
            timed.saved.restore(thread);
            write(temps_at, timed.temps);
            return Err(format!(
                "the sleep reset tree {RESET_SLEEP_TREE:#06x} failed (code {code})"
            ));
        }
        let push: Push = std::mem::transmute(PUSH_FRAME);
        if push(thread, table, none.as_ptr(), HOST_TREE as u32, 0, me as u32, 0, 1) == 0 {
            timed.saved.restore(thread);
            return Err(format!("couldn't push the host tree {HOST_TREE:#06x}"));
        }
        if push(thread, table, args.as_ptr(), tree as u32, 0, me as u32, 0, kind) == 0 {
            timed.saved.restore(thread);
            return Err(format!("couldn't push tree {tree:#06x}"));
        }
        *TIMED.lock().unwrap_or_else(|e| e.into_inner()) = Some(timed);
        TIMED_THREAD.store(thread, Ordering::Relaxed);
        Ok(me)
    }
}

/// The timed test's progress. A test that is over, or aborted, is cleaned up: after an error or an
/// abort the frames it left are popped and the thread's bookkeeping put back, and its temps are
/// restored either way, if its object is still there. Main thread.
pub fn timed_status(abort: bool) -> Result<TimedStatus, String> {
    if DROPPED.swap(false, Ordering::Relaxed) {
        return Err("the game left the lot, so the timed test was dropped".into());
    }
    on_lot()?;
    let mut slot = TIMED.lock().unwrap_or_else(|e| e.into_inner());
    let Some(timed) = slot.as_ref() else {
        return Err("no timed test is running".into());
    };
    if timed.error.is_none() && timed.exit.is_none() && !abort {
        return Ok(TimedStatus {
            result: "running",
            me: timed.me,
            reports: timed.reports.clone(),
            error: None,
        });
    }
    let Some(timed) = slot.take() else {
        return Err("no timed test is running".into());
    };
    drop(slot);
    TIMED_THREAD.store(0, Ordering::Relaxed);
    if !still(timed.object, timed.me, timed.guid) {
        return Err(format!("object {} is gone; its thread wasn't restored", timed.me));
    }
    unsafe {
        // After a normal exit the host tree has returned to what the thread was running.
        if timed.exit.is_none() || timed.error.is_some() {
            timed.saved.restore(timed.thread);
        }
        write(timed.temps_at, timed.temps);
    }
    Ok(TimedStatus {
        result: match (&timed.error, timed.exit) {
            (Some(_), _) => "error",
            (None, Some(true)) => "true",
            (None, Some(false)) => "false",
            (None, None) => "aborted",
        },
        me: timed.me,
        reports: timed.reports,
        error: timed.error,
    })
}

//! In-game tests (`docs/in-game-tests.md`): runs a tree to completion on a lot object, collects
//! the values its checks report, and catches a VM error instead of letting the game handle it.
//!
//! A test runs from the main-thread pump, between frames, so it also runs while the game is
//! paused. It uses the same engine entry as Run Tree by Name's immediate modes. Afterwards the
//! object's thread is put back as it was: its temps, and after an error its frame stack and the
//! run's bookkeeping, which the error skipped.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use serde::Serialize;

use crate::game::{self, Frame, expect_bytes};

/// Test trees report through this global tree: `(check, actual, expected)`.
pub const REPORT_TREE: u16 = 0x0fff;
/// The largest object ID searched when no object is named.
const MAX_OBJECT_ID: usize = 4096;

/// Runs a tree to completion on a thread and returns its exit:
/// `thiscall(thread, tree table, stack object, tree, Me, 4, args, 0, 0) -> bool`.
const RUN_TREE_NOW: usize = 0x008c_84e0;
const RUN_TREE_NOW_BYTES: [u8; 10] = [0x8b, 0x44, 0x24, 0x20, 0x8b, 0x54, 0x24, 0x18, 0x53, 0x56];
/// Slot 0x34 of every VM thread's vtable is the step function. An object's thread is at
/// object + 4; each object class has its own vtables.
const THREAD_STEP: usize = 0x34;
/// Set while a synchronous run is in progress; the run saves and restores it.
const SYNC_RUN_FLAG: usize = 0x0140_b8d0;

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

/// The lot's object table, as last seen by the step hook.
static TABLE: AtomicUsize = AtomicUsize::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static REPORTS: Mutex<Vec<Report>> = Mutex::new(Vec::new());
/// The first VM error raised during the test, as `valid << 48 | code << 32 | tree << 16 | node`.
static FIRST_ERROR: AtomicU64 = AtomicU64::new(0);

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
    expect_bytes("run tree now", RUN_TREE_NOW, &RUN_TREE_NOW_BYTES)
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

/// Called by the step hook for every node: remembers the object table and collects reports.
/// `thread` and `frame` are the game's own, valid for the call.
pub fn on_step(thread: usize, frame: usize) {
    unsafe {
        if slot(thread, THREAD_STEP) == game::STEP_THREAD {
            TABLE.store(read::<usize>(thread - 4 + OBJECT_TABLE), Ordering::Relaxed);
        }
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
pub fn on_vm_error(code: u32, top: Option<&Frame>) {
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

/// The lot's objects. Main thread.
pub fn objects() -> Result<Vec<Object>, String> {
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
    let object = match me {
        Some(id) => unsafe { object(id) }.ok_or(format!("no object {id}"))?,
        None => (1..=MAX_OBJECT_ID as u16)
            .filter_map(|id| unsafe { object(id) })
            .find(|&object| guid_filter.is_none_or(|g| unsafe { guid(object) } == g))
            .ok_or("no matching object on the lot")?,
    };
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

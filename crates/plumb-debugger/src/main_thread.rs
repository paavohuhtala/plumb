//! Running plugin code on the game's main thread, between frames.
//!
//! The game pumps window messages with `PeekMessageA` once per frame on its main thread. A detour
//! on it calls the per-frame callbacks and drains a queue of jobs before handing over to the
//! original. Other threads queue a job and post `WM_NULL` to the main thread, so a job also runs
//! while the game waits for messages. A job that hasn't started when its caller stops waiting is
//! cancelled and never runs.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use minhook::MinHook;
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, GetThreadTimes, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PostThreadMessageA, WM_NULL};

use crate::detour::guarded;
use crate::log;

type Job = Box<dyn FnOnce() + Send>;
type PeekFn = unsafe extern "system" fn(*mut MSG, HWND, u32, u32, u32) -> i32;

static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static CALLBACKS: Mutex<Vec<fn(u32)>> = Mutex::new(Vec::new());
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
static ORIGINAL_PEEK: AtomicUsize = AtomicUsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
/// The game state as of the last pump; 0 before the state machine exists.
static STATE: AtomicU32 = AtomicU32::new(0);

// A job's progress.
const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const CANCELLED: u8 = 2;

/// Hooks the message pump.
pub fn install() -> Result<(), String> {
    let main = main_thread_id().ok_or("no main thread found")?;
    MAIN_THREAD.store(main, Ordering::Relaxed);
    unsafe {
        let user32 = GetModuleHandleA(c"user32.dll".as_ptr().cast());
        if user32.is_null() {
            return Err("user32.dll isn't loaded".into());
        }
        let peek = GetProcAddress(user32, c"PeekMessageA".as_ptr().cast()).ok_or("no PeekMessageA")?;
        let target = peek as *mut c_void;
        let original = MinHook::create_hook(target, peek_hook as PeekFn as *mut c_void)
            .map_err(|status| format!("create PeekMessageA hook: {status:?}"))?;
        ORIGINAL_PEEK.store(original as usize, Ordering::Relaxed);
        MinHook::enable_hook(target).map_err(|status| format!("enable PeekMessageA hook: {status:?}"))?;
    }
    log::line(format_args!("main thread {main}"));
    Ok(())
}

/// The game's main thread, once [`install`] has found it.
pub fn id() -> u32 {
    MAIN_THREAD.load(Ordering::Relaxed)
}

/// The game state as of the last pump; 0 before the state machine exists.
pub fn state() -> u32 {
    STATE.load(Ordering::Relaxed)
}

/// Calls `callback` with the game state on every pump.
pub fn on_pump(callback: fn(u32)) {
    CALLBACKS.lock().unwrap_or_else(|e| e.into_inner()).push(callback);
}

/// Runs `job` on the main thread and waits for its result. A job that hasn't started within
/// `timeout` is cancelled; one that has is waited for.
pub fn run<T: Send + 'static>(timeout: Duration, job: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (sender, receiver) = mpsc::channel();
    let state = Arc::new(AtomicU8::new(QUEUED));
    let job_state = Arc::clone(&state);
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(Box::new(move || {
            if job_state
                .compare_exchange(QUEUED, STARTED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                let _ = sender.send(job());
            }
        }));
    unsafe { PostThreadMessageA(MAIN_THREAD.load(Ordering::Relaxed), WM_NULL, 0, 0) };
    const PANICKED: &str = "the request panicked";
    match receiver.recv_timeout(timeout) {
        Ok(value) => Ok(value),
        Err(RecvTimeoutError::Disconnected) => Err(PANICKED.into()),
        Err(RecvTimeoutError::Timeout) => {
            if state
                .compare_exchange(QUEUED, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                Err("the game's main thread didn't get to the request in time; it was cancelled".into())
            } else {
                receiver.recv().map_err(|_| PANICKED.into())
            }
        }
    }
}

unsafe extern "system" fn peek_hook(msg: *mut MSG, window: HWND, first: u32, last: u32, remove: u32) -> i32 {
    if unsafe { GetCurrentThreadId() } == MAIN_THREAD.load(Ordering::Relaxed) && !RUNNING.swap(true, Ordering::Acquire)
    {
        guarded("the pump callbacks", (), || {
            let state = crate::game::state_if_created().unwrap_or(0);
            STATE.store(state, Ordering::Relaxed);
            let callbacks = CALLBACKS.lock().unwrap_or_else(|e| e.into_inner()).clone();
            for callback in callbacks {
                callback(state);
            }
        });
        loop {
            let job = QUEUE.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
            let Some(job) = job else { break };
            if catch_unwind(AssertUnwindSafe(job)).is_err() {
                log::line(format_args!("an automation request panicked"));
            }
        }
        RUNNING.store(false, Ordering::Release);
    }
    let original: PeekFn = unsafe { std::mem::transmute(ORIGINAL_PEEK.load(Ordering::Relaxed)) };
    unsafe { original(msg, window, first, last, remove) }
}

/// The process's first thread, the one the game's `WinMain` runs on.
fn main_thread_id() -> Option<u32> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let process = GetCurrentProcessId();
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut best: Option<(u64, u32)> = None;
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == process
                && let Some(created) = creation_time(entry.th32ThreadID)
                && best.is_none_or(|(time, _)| created < time)
            {
                best = Some((created, entry.th32ThreadID));
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        best.map(|(_, id)| id)
    }
}

fn creation_time(thread: u32) -> Option<u64> {
    unsafe {
        let handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, thread);
        if handle.is_null() {
            return None;
        }
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        let ok = GetThreadTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0;
        CloseHandle(handle);
        ok.then_some((created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64)
    }
}

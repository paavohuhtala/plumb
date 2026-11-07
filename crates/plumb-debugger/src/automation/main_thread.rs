//! Runs plugin code on the game's main thread, between frames.
//!
//! The game pumps window messages with `PeekMessageA` once per frame on its main thread. A detour
//! on it drains a queue of jobs before handing over to the original. Other threads queue a job
//! and post `WM_NULL` to the main thread, so a job also runs while the game waits for messages.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc;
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

use crate::log;

type Job = Box<dyn FnOnce() + Send>;
type PeekFn = unsafe extern "system" fn(*mut MSG, HWND, u32, u32, u32) -> i32;

static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
static ORIGINAL_PEEK: AtomicUsize = AtomicUsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Hooks the message pump. Called while the game is still starting, before its main thread runs.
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

/// Runs `job` on the main thread and waits for its result.
pub fn run<T: Send + 'static>(timeout: Duration, job: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (sender, receiver) = mpsc::channel();
    QUEUE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(Box::new(move || {
            let _ = sender.send(job());
        }));
    unsafe { PostThreadMessageA(MAIN_THREAD.load(Ordering::Relaxed), WM_NULL, 0, 0) };
    receiver
        .recv_timeout(timeout)
        .map_err(|_| "the game's main thread didn't run the request in time".into())
}

unsafe extern "system" fn peek_hook(msg: *mut MSG, window: HWND, first: u32, last: u32, remove: u32) -> i32 {
    if unsafe { GetCurrentThreadId() } == MAIN_THREAD.load(Ordering::Relaxed) && !RUNNING.swap(true, Ordering::Acquire)
    {
        crate::profile::on_pump();
        if crate::patches::any() {
            crate::patches::on_pump(super::engine::game_state_if_created().unwrap_or(0));
        }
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

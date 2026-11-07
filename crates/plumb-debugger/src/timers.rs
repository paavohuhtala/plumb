//! Function timers for the load profile: inclusive time and calls of chosen game functions, given
//! by the `automation.profile_functions` setting as `<hex address>[=name],…` (`plumb game run
//! --profile-function`).
//!
//! Each target gets a stub, `push <index>; jmp entry`, as its detour. `entry` saves the caller's
//! return address on a per-thread shadow stack, replaces it with `exit`, and jumps to the original
//! function; `exit` takes the time and returns to the saved address. Both preserve every register
//! and the flags, so a target can have any calling convention. A C++ exception that unwinds
//! through a target leaves its entry behind; `exit` finds its own entry by stack address and drops
//! any deeper ones. Recursive calls count once, at the outermost call on each thread.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use minhook::MinHook;
use serde_json::{Value, json};
use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::log;

const MAX: usize = 64;
const DEPTH: usize = 96;
const STUB: usize = 10;

struct Timer {
    address: AtomicUsize,
    original: AtomicUsize,
    calls: AtomicU64,
    ticks: AtomicU64,
    main_ticks: AtomicU64,
    max_ticks: AtomicU64,
}

static TIMERS: [Timer; MAX] = [const {
    Timer {
        address: AtomicUsize::new(0),
        original: AtomicUsize::new(0),
        calls: AtomicU64::new(0),
        ticks: AtomicU64::new(0),
        main_ticks: AtomicU64::new(0),
        max_ticks: AtomicU64::new(0),
    }
}; MAX];
static NAMES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static COUNT: AtomicUsize = AtomicUsize::new(0);
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
struct Entry {
    /// Where the return address was on the stack.
    slot: usize,
    ret: usize,
    id: u16,
    start: u64,
}

struct Shadow {
    len: usize,
    entries: [Entry; DEPTH],
    depth: [u16; MAX],
}

thread_local! {
    static SHADOW: UnsafeCell<Shadow> = const {
        UnsafeCell::new(Shadow {
            len: 0,
            entries: [Entry { slot: 0, ret: 0, id: 0, start: 0 }; DEPTH],
            depth: [0; MAX],
        })
    };
}

fn now() -> u64 {
    let mut t = 0i64;
    unsafe { QueryPerformanceCounter(&mut t) };
    t as u64
}

/// Installs the timers the launcher asked for. Called before the game's main thread runs.
pub fn install(main_thread: u32) -> Result<(), String> {
    let list = &crate::config::get().automation.profile_functions;
    if list.is_empty() {
        return Ok(());
    }
    MAIN_THREAD.store(main_thread, Ordering::Relaxed);
    let targets: Vec<(usize, String)> = list
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|item| {
            let (address, name) = item.split_once('=').unwrap_or((item, ""));
            let address = usize::from_str_radix(address.trim().trim_start_matches("0x"), 16)
                .map_err(|_| format!("bad address in profile_functions: {item}"))?;
            let name = if name.is_empty() {
                format!("sub_{address:x}")
            } else {
                name.trim().to_owned()
            };
            Ok((address, name))
        })
        .collect::<Result<_, String>>()?;
    if targets.len() > MAX {
        return Err(format!("at most {MAX} function timers"));
    }
    let stubs = unsafe {
        VirtualAlloc(
            std::ptr::null(),
            MAX * STUB,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        ) as *mut u8
    };
    if stubs.is_null() {
        return Err("VirtualAlloc failed".into());
    }
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    for (i, (address, name)) in targets.into_iter().enumerate() {
        unsafe {
            let stub = stubs.add(i * STUB);
            // push imm32; jmp rel32
            *stub = 0x68;
            (stub.add(1) as *mut u32).write_unaligned(i as u32);
            *stub.add(5) = 0xE9;
            let next = stub.add(10) as usize;
            (stub.add(6) as *mut u32)
                .write_unaligned((entry as unsafe extern "C" fn() as usize).wrapping_sub(next) as u32);
            TIMERS[i].address.store(address, Ordering::Relaxed);
            match MinHook::create_hook(address as *mut c_void, stub as *mut c_void) {
                Ok(original) => {
                    TIMERS[i].original.store(original as usize, Ordering::Relaxed);
                    if let Err(status) = MinHook::enable_hook(address as *mut c_void) {
                        log::line(format_args!("enable timer for {name}: {status:?}"));
                    }
                }
                Err(status) => log::line(format_args!("no timer for {name} ({address:#x}): {status:?}")),
            }
        }
        names.push(name);
        COUNT.store(i + 1, Ordering::Release);
    }
    Ok(())
}

/// Called by `entry` with the stack slot that holds the timer's index, just below the caller's
/// return address. Writes the original function's address into that slot for `entry` to return
/// to, and `exit` over the return address.
unsafe extern "C" fn on_entry(slot: *mut usize) {
    let id = unsafe { *slot };
    let ret_slot = unsafe { slot.add(1) };
    unsafe { *slot = TIMERS[id].original.load(Ordering::Relaxed) };
    let _ = SHADOW.try_with(|shadow| {
        let shadow = unsafe { &mut *shadow.get() };
        if shadow.len == DEPTH {
            return;
        }
        shadow.entries[shadow.len] = Entry {
            slot: ret_slot as usize,
            ret: unsafe { *ret_slot },
            id: id as u16,
            start: if shadow.depth[id] == 0 { now() } else { 0 },
        };
        shadow.depth[id] += 1;
        shadow.len += 1;
        unsafe { *ret_slot = exit as unsafe extern "C" fn() as usize };
    });
}

/// Called by `exit` with the slot to fill with the saved return address.
unsafe extern "C" fn on_exit(slot: *mut usize) {
    let end = now();
    let mut ret = 0;
    let _ = SHADOW.try_with(|shadow| {
        let shadow = unsafe { &mut *shadow.get() };
        // The entries still live on the stack are above this one's slot; entries left by an
        // exception are deeper. This call's entry is the first one at or below `slot`.
        let Some(k) = shadow.entries[..shadow.len]
            .iter()
            .position(|e| e.slot <= slot as usize)
        else {
            return;
        };
        for e in &shadow.entries[k + 1..shadow.len] {
            shadow.depth[e.id as usize] = shadow.depth[e.id as usize].saturating_sub(1);
        }
        let e = shadow.entries[k];
        shadow.len = k;
        let id = e.id as usize;
        shadow.depth[id] = shadow.depth[id].saturating_sub(1);
        ret = e.ret;
        let timer = &TIMERS[id];
        timer.calls.fetch_add(1, Ordering::Relaxed);
        if shadow.depth[id] == 0 && e.start != 0 {
            let ticks = end.saturating_sub(e.start);
            timer.ticks.fetch_add(ticks, Ordering::Relaxed);
            timer.max_ticks.fetch_max(ticks, Ordering::Relaxed);
            if unsafe { GetCurrentThreadId() } == MAIN_THREAD.load(Ordering::Relaxed) {
                timer.main_ticks.fetch_add(ticks, Ordering::Relaxed);
            }
        }
    });
    // Without an entry there is nowhere to return to; that can't happen for a call that went
    // through `entry`, which only replaces the return address after recording it.
    unsafe { *slot = ret };
}

#[unsafe(naked)]
unsafe extern "C" fn entry() {
    core::arch::naked_asm!(
        "pushfd",
        "pushad",
        "lea eax, [esp + 36]",
        "push eax",
        "call {on_entry}",
        "add esp, 4",
        "popad",
        "popfd",
        "ret",
        on_entry = sym on_entry,
    );
}

#[unsafe(naked)]
unsafe extern "C" fn exit() {
    core::arch::naked_asm!(
        "push 0",
        "pushfd",
        "pushad",
        "lea eax, [esp + 36]",
        "push eax",
        "call {on_exit}",
        "add esp, 4",
        "popad",
        "popfd",
        "ret",
        on_exit = sym on_exit,
    );
}

/// Each timer's calls and inclusive time so far, in milliseconds.
pub fn report() -> Value {
    let mut frequency = 0i64;
    unsafe { QueryPerformanceFrequency(&mut frequency) };
    let ms = |ticks: u64| ticks as f64 * 1000.0 / frequency.max(1) as f64;
    let names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let count = COUNT.load(Ordering::Acquire);
    Value::Array(
        (0..count)
            .map(|i| {
                let t = &TIMERS[i];
                json!({
                    "address": format!("{:#x}", t.address.load(Ordering::Relaxed)),
                    "name": names.get(i),
                    "calls": t.calls.load(Ordering::Relaxed),
                    "ms": ms(t.ticks.load(Ordering::Relaxed)),
                    "main_ms": ms(t.main_ticks.load(Ordering::Relaxed)),
                    "max_ms": ms(t.max_ticks.load(Ordering::Relaxed)),
                })
            })
            .collect(),
    )
}

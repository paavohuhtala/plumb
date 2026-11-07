//! Load-time profile, on when the launcher sets `PLUMB_GAME_PROFILE=1` (`plumb game run
//! --profile`). The main thread's message pump records each change of game state and lot mode with
//! the time since the process started, the main thread's and the process's CPU time, and the
//! counters below. Detours on the file and sleep functions the executable imports count calls,
//! bytes and the time spent in them, split between the main thread and the others, and per file.
//! Method and findings: `docs/research/load-times.md`.

use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Instant;

use minhook::MinHook;
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{FILETIME, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetCurrentThreadId, GetProcessTimes, GetSystemTimes, GetThreadTimes,
};

use crate::detour::guarded;
use crate::log;

const VARIABLE: &str = "PLUMB_GAME_PROFILE";

static ENABLED: AtomicBool = AtomicBool::new(false);
static MAIN_THREAD: AtomicU32 = AtomicU32::new(0);
/// The plugin's own threads, whose sleeps and reads aren't the game's.
static OWN_THREADS: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];

/// Counters, per thread class (0 main, 1 other).
#[derive(Clone, Copy)]
#[repr(usize)]
enum C {
    Opens,
    OpenNs,
    OpenFails,
    Reads,
    ReadBytes,
    ReadNs,
    Seeks,
    SeekNs,
    Finds,
    FindNs,
    Attributes,
    AttributeNs,
    Sizes,
    Maps,
    MapNs,
    Sleeps,
    ZeroSleeps,
    SleepMs,
    SleepNs,
}
const COUNTERS: usize = C::SleepNs as usize + 1;
const NAMES: [&str; COUNTERS] = [
    "opens",
    "open_ns",
    "open_fails",
    "reads",
    "read_bytes",
    "read_ns",
    "seeks",
    "seek_ns",
    "finds",
    "find_ns",
    "attributes",
    "attribute_ns",
    "sizes",
    "maps",
    "map_ns",
    "sleeps",
    "zero_sleeps",
    "sleep_ms",
    "sleep_ns",
];
static COUNT: [[AtomicU64; COUNTERS]; 2] = [const { [const { AtomicU64::new(0) }; COUNTERS] }; 2];

#[derive(Default)]
struct FileStats {
    path: String,
    opens: u64,
    open_ns: u64,
    reads: u64,
    bytes: u64,
    read_ns: u64,
    seeks: u64,
    main_ns: u64,
    first_us: u64,
    last_us: u64,
}

#[derive(Default)]
struct Files {
    by_path: HashMap<String, usize>,
    by_handle: HashMap<usize, usize>,
    stats: Vec<FileStats>,
}

static FILES: Mutex<Option<Files>> = Mutex::new(None);
static TIMELINE: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static LAST_SCREEN: Mutex<Option<(u32, Option<u32>)>> = Mutex::new(None);
static PUMPS: AtomicU64 = AtomicU64::new(0);
/// The process's creation time, as a `FILETIME`.
static CREATED: AtomicU64 = AtomicU64::new(0);

type CreateFileAFn = unsafe extern "system" fn(*const u8, u32, u32, *const c_void, u32, u32, HANDLE) -> HANDLE;
type CreateFileWFn = unsafe extern "system" fn(*const u16, u32, u32, *const c_void, u32, u32, HANDLE) -> HANDLE;
type ReadFileFn = unsafe extern "system" fn(HANDLE, *mut c_void, u32, *mut u32, *mut c_void) -> i32;
type SetFilePointerFn = unsafe extern "system" fn(HANDLE, i32, *mut i32, u32) -> u32;
type FindFirstFn = unsafe extern "system" fn(*const u8, *mut c_void) -> HANDLE;
type FindNextFn = unsafe extern "system" fn(HANDLE, *mut c_void) -> i32;
type AttributesFn = unsafe extern "system" fn(*const u8) -> u32;
type SizeFn = unsafe extern "system" fn(HANDLE, *mut u32) -> u32;
type MapViewFn = unsafe extern "system" fn(HANDLE, u32, u32, u32, usize) -> *mut c_void;
type SleepFn = unsafe extern "system" fn(u32);
type SleepExFn = unsafe extern "system" fn(u32, i32) -> u32;
type PeriodFn = unsafe extern "system" fn(u32) -> u32;

static ORIGINALS: [AtomicU64; 13] = [const { AtomicU64::new(0) }; 13];

fn original<T: Copy>(i: usize) -> T {
    let address = ORIGINALS[i].load(Ordering::Relaxed) as usize;
    unsafe { std::mem::transmute_copy(&address) }
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Marks the calling thread as the plugin's own.
pub fn own_thread() {
    let id = unsafe { GetCurrentThreadId() };
    for slot in &OWN_THREADS {
        if slot
            .compare_exchange(0, id, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            return;
        }
    }
}

/// Forgets the calling thread as the plugin's own, before it ends.
pub fn release_thread() {
    let id = unsafe { GetCurrentThreadId() };
    for slot in &OWN_THREADS {
        let _ = slot.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

fn is_own(id: u32) -> bool {
    OWN_THREADS.iter().any(|t| t.load(Ordering::Relaxed) == id)
}

/// Installs the detours when the launcher asked for a profile. Called before the game's main
/// thread runs.
pub fn install(main_thread: u32) -> Result<(), String> {
    if !std::env::var(VARIABLE).is_ok_and(|v| v == "1") {
        return Ok(());
    }
    MAIN_THREAD.store(main_thread, Ordering::Relaxed);
    unsafe {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user);
        CREATED.store(filetime(created), Ordering::Relaxed);
    }
    *FILES.lock().unwrap_or_else(|e| e.into_inner()) = Some(Files::default());
    let hooks: [(&CStr, *mut c_void); 13] = [
        (c"CreateFileA", create_file_a as CreateFileAFn as *mut c_void),
        (c"CreateFileW", create_file_w as CreateFileWFn as *mut c_void),
        (c"ReadFile", read_file as ReadFileFn as *mut c_void),
        (c"SetFilePointer", set_file_pointer as SetFilePointerFn as *mut c_void),
        (c"FindFirstFileA", find_first as FindFirstFn as *mut c_void),
        (c"FindNextFileA", find_next as FindNextFn as *mut c_void),
        (c"GetFileAttributesA", attributes as AttributesFn as *mut c_void),
        (c"GetFileSize", file_size as SizeFn as *mut c_void),
        (c"MapViewOfFile", map_view as MapViewFn as *mut c_void),
        (c"Sleep", sleep as SleepFn as *mut c_void),
        (c"SleepEx", sleep_ex as SleepExFn as *mut c_void),
        (c"timeBeginPeriod", begin_period as PeriodFn as *mut c_void),
        (c"timeEndPeriod", end_period as PeriodFn as *mut c_void),
    ];
    unsafe {
        let kernel32 = GetModuleHandleA(c"kernel32.dll".as_ptr().cast());
        let winmm = GetModuleHandleA(c"winmm.dll".as_ptr().cast());
        if kernel32.is_null() || winmm.is_null() {
            return Err("kernel32.dll or winmm.dll isn't loaded".into());
        }
        for (i, (name, detour)) in hooks.iter().enumerate() {
            let module = if i < 11 { kernel32 } else { winmm };
            let target = GetProcAddress(module, name.as_ptr().cast()).ok_or(format!("no {name:?}"))? as *mut c_void;
            let original =
                MinHook::create_hook(target, *detour).map_err(|status| format!("create {name:?} hook: {status:?}"))?;
            ORIGINALS[i].store(original as usize as u64, Ordering::Relaxed);
        }
        MinHook::enable_all_hooks().map_err(|status| format!("enable profile hooks: {status:?}"))?;
    }
    ENABLED.store(true, Ordering::Relaxed);
    record("plugin", None);
    log::line(format_args!("load profile on"));
    Ok(())
}

fn filetime(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

/// Microseconds since the process was created, and the process's CPU time in microseconds.
fn process_times() -> (u64, u64) {
    unsafe {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user);
        (now_us(), (filetime(kernel) + filetime(user)) / 10)
    }
}

/// Microseconds since the process was created.
fn now_us() -> u64 {
    let mut now = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    unsafe { GetSystemTimePreciseAsFileTime(&mut now) };
    filetime(now).saturating_sub(CREATED.load(Ordering::Relaxed)) / 10
}

/// The calling thread's CPU time in microseconds.
fn thread_cpu_us() -> u64 {
    unsafe {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        GetThreadTimes(GetCurrentThread(), &mut created, &mut exited, &mut kernel, &mut user);
        (filetime(kernel) + filetime(user)) / 10
    }
}

fn counters() -> Value {
    let mut out = serde_json::Map::new();
    for (class, name) in [(0, "main"), (1, "other")] {
        let mut fields = serde_json::Map::new();
        for (i, counter) in NAMES.iter().enumerate() {
            fields.insert((*counter).into(), json!(COUNT[class][i].load(Ordering::Relaxed)));
        }
        out.insert(name.into(), Value::Object(fields));
    }
    Value::Object(out)
}

/// The whole system's busy and total CPU time over all processors, in microseconds.
fn system_times() -> (u64, u64) {
    unsafe {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut idle, mut kernel, mut user) = (zero, zero, zero);
        GetSystemTimes(&mut idle, &mut kernel, &mut user);
        // Kernel time includes idle time.
        let total = filetime(kernel) + filetime(user);
        (total.saturating_sub(filetime(idle)) / 10, total / 10)
    }
}

/// Appends a timeline entry. On the main thread, `main_cpu_us` is its CPU time.
fn record(event: &str, screen: Option<(u32, Option<u32>)>) {
    let (t, cpu) = process_times();
    let (system_busy, system_total) = system_times();
    let on_main = unsafe { GetCurrentThreadId() } == MAIN_THREAD.load(Ordering::Relaxed);
    let entry = json!({
        "event": event,
        "t_us": t,
        "state": screen.map(|s| s.0),
        "lot_mode": screen.and_then(|s| s.1),
        "process_cpu_us": cpu,
        "system_busy_us": system_busy,
        "system_total_us": system_total,
        "main_cpu_us": on_main.then(thread_cpu_us),
        "pumps": PUMPS.load(Ordering::Relaxed),
        "counters": counters(),
        "functions": crate::timers::report(),
    });
    TIMELINE.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
}

/// Called by the message pump detour on the main thread.
pub fn on_pump() {
    if !enabled() {
        return;
    }
    PUMPS.fetch_add(1, Ordering::Relaxed);
    let screen = crate::automation::screen();
    let mut last = LAST_SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    if *last != Some(screen) {
        let first = last.is_none();
        *last = Some(screen);
        drop(last);
        record(if first { "first pump" } else { "screen" }, Some(screen));
    }
}

/// The profile so far: the timeline, the counters now, and the files by time spent.
pub fn report(files: usize) -> Result<Value, String> {
    if !enabled() {
        return Err(format!("the game wasn't started with {VARIABLE}=1"));
    }
    record("report", None);
    let timeline = TIMELINE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let mut stats: Vec<&FileStats> = guard.as_ref().map(|f| f.stats.iter().collect()).unwrap_or_default();
    let total_files = stats.len();
    stats.sort_by_key(|s| std::cmp::Reverse(s.read_ns + s.open_ns));
    let mut dirs: HashMap<String, [u64; 6]> = HashMap::new();
    for s in &stats {
        let dir = s
            .path
            .rsplit_once(['\\', '/'])
            .map_or("", |(d, _)| d)
            .to_ascii_lowercase()
            .replace('/', "\\");
        let d = dirs.entry(dir).or_default();
        d[0] += 1;
        d[1] += s.opens;
        d[2] += s.reads;
        d[3] += s.bytes;
        d[4] += s.read_ns + s.open_ns;
        d[5] += s.main_ns;
    }
    let mut dirs: Vec<_> = dirs.into_iter().collect();
    dirs.sort_by_key(|(_, d)| std::cmp::Reverse(d[4]));
    let file = |s: &&FileStats| {
        json!({
            "path": s.path, "opens": s.opens, "open_ns": s.open_ns, "reads": s.reads, "bytes": s.bytes,
            "read_ns": s.read_ns, "seeks": s.seeks, "main_ns": s.main_ns,
            "first_us": s.first_us, "last_us": s.last_us,
        })
    };
    Ok(json!({
        "timeline": timeline,
        "total_files": total_files,
        "patches": crate::patches::report(),
        "files": stats.iter().take(files).map(file).collect::<Vec<_>>(),
        "dirs": dirs.iter().map(|(dir, d)| json!({
            "dir": dir, "files": d[0], "opens": d[1], "reads": d[2], "bytes": d[3], "ns": d[4], "main_ns": d[5],
        })).collect::<Vec<_>>(),
    }))
}

/// The thread class of the caller, or `None` for the plugin's own threads.
fn class() -> Option<usize> {
    let id = unsafe { GetCurrentThreadId() };
    if id == MAIN_THREAD.load(Ordering::Relaxed) {
        Some(0)
    } else if is_own(id) {
        None
    } else {
        Some(1)
    }
}

fn add(class: usize, counter: C, value: u64) {
    COUNT[class][counter as usize].fetch_add(value, Ordering::Relaxed);
}

fn elapsed_ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

fn opened(class: usize, path: String, handle: HANDLE, ns: u64) {
    add(class, C::OpenNs, ns);
    if handle == INVALID_HANDLE_VALUE {
        add(class, C::OpenFails, 1);
        return;
    }
    add(class, C::Opens, 1);
    let t = now_us();
    let mut guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(files) = guard.as_mut() else { return };
    let key = path.to_ascii_lowercase();
    let index = match files.by_path.get(&key) {
        Some(&i) => i,
        None => {
            files.stats.push(FileStats {
                path,
                first_us: t,
                ..FileStats::default()
            });
            files.by_path.insert(key, files.stats.len() - 1);
            files.stats.len() - 1
        }
    };
    files.by_handle.insert(handle as usize, index);
    let s = &mut files.stats[index];
    s.opens += 1;
    s.open_ns += ns;
    s.last_us = t;
    if class == 0 {
        s.main_ns += ns;
    }
}

/// Applies `f` to the stats of the file behind `handle`, if the detours saw it opened.
fn with_file(handle: HANDLE, f: impl FnOnce(&mut FileStats)) -> bool {
    let mut guard = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let Some(files) = guard.as_mut() else { return false };
    let Some(&index) = files.by_handle.get(&(handle as usize)) else {
        return false;
    };
    f(&mut files.stats[index]);
    true
}

unsafe extern "system" fn create_file_a(
    name: *const u8,
    access: u32,
    share: u32,
    security: *const c_void,
    disposition: u32,
    flags: u32,
    template: HANDLE,
) -> HANDLE {
    let start = Instant::now();
    let handle = unsafe { original::<CreateFileAFn>(0)(name, access, share, security, disposition, flags, template) };
    guarded("CreateFileA hook", (), || {
        if let Some(class) = class()
            && !name.is_null()
        {
            let path = unsafe { CStr::from_ptr(name.cast()) }.to_string_lossy().into_owned();
            opened(class, path, handle, elapsed_ns(start));
        }
    });
    handle
}

unsafe extern "system" fn create_file_w(
    name: *const u16,
    access: u32,
    share: u32,
    security: *const c_void,
    disposition: u32,
    flags: u32,
    template: HANDLE,
) -> HANDLE {
    let start = Instant::now();
    let handle = unsafe { original::<CreateFileWFn>(1)(name, access, share, security, disposition, flags, template) };
    guarded("CreateFileW hook", (), || {
        if let Some(class) = class()
            && !name.is_null()
        {
            let length = (0..).take_while(|&i| unsafe { *name.add(i) } != 0).count();
            let path = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, length) });
            opened(class, path, handle, elapsed_ns(start));
        }
    });
    handle
}

unsafe extern "system" fn read_file(
    handle: HANDLE,
    buffer: *mut c_void,
    length: u32,
    read: *mut u32,
    overlapped: *mut c_void,
) -> i32 {
    let start = Instant::now();
    let ok = unsafe { original::<ReadFileFn>(2)(handle, buffer, length, read, overlapped) };
    guarded("ReadFile hook", (), || {
        if let Some(class) = class() {
            let ns = elapsed_ns(start);
            let bytes = if read.is_null() { length } else { unsafe { *read } } as u64;
            let t = now_us();
            if with_file(handle, |s| {
                s.reads += 1;
                s.bytes += bytes;
                s.read_ns += ns;
                s.last_us = t;
                if class == 0 {
                    s.main_ns += ns;
                }
            }) {
                add(class, C::Reads, 1);
                add(class, C::ReadBytes, bytes);
                add(class, C::ReadNs, ns);
            }
        }
    });
    ok
}

unsafe extern "system" fn set_file_pointer(handle: HANDLE, low: i32, high: *mut i32, method: u32) -> u32 {
    let start = Instant::now();
    let result = unsafe { original::<SetFilePointerFn>(3)(handle, low, high, method) };
    guarded("SetFilePointer hook", (), || {
        if let Some(class) = class() {
            let ns = elapsed_ns(start);
            if with_file(handle, |s| s.seeks += 1) {
                add(class, C::Seeks, 1);
                add(class, C::SeekNs, ns);
            }
        }
    });
    result
}

unsafe extern "system" fn find_first(pattern: *const u8, data: *mut c_void) -> HANDLE {
    let start = Instant::now();
    let result = unsafe { original::<FindFirstFn>(4)(pattern, data) };
    guarded("FindFirstFile hook", (), || {
        if let Some(class) = class() {
            add(class, C::Finds, 1);
            add(class, C::FindNs, elapsed_ns(start));
        }
    });
    result
}

unsafe extern "system" fn find_next(handle: HANDLE, data: *mut c_void) -> i32 {
    let start = Instant::now();
    let result = unsafe { original::<FindNextFn>(5)(handle, data) };
    guarded("FindNextFile hook", (), || {
        if let Some(class) = class() {
            add(class, C::Finds, 1);
            add(class, C::FindNs, elapsed_ns(start));
        }
    });
    result
}

unsafe extern "system" fn attributes(path: *const u8) -> u32 {
    let start = Instant::now();
    let result = unsafe { original::<AttributesFn>(6)(path) };
    guarded("GetFileAttributes hook", (), || {
        if let Some(class) = class() {
            add(class, C::Attributes, 1);
            add(class, C::AttributeNs, elapsed_ns(start));
        }
    });
    result
}

unsafe extern "system" fn file_size(handle: HANDLE, high: *mut u32) -> u32 {
    let result = unsafe { original::<SizeFn>(7)(handle, high) };
    guarded("GetFileSize hook", (), || {
        if let Some(class) = class() {
            add(class, C::Sizes, 1);
        }
    });
    result
}

unsafe extern "system" fn map_view(mapping: HANDLE, access: u32, high: u32, low: u32, size: usize) -> *mut c_void {
    let start = Instant::now();
    let result = unsafe { original::<MapViewFn>(8)(mapping, access, high, low, size) };
    guarded("MapViewOfFile hook", (), || {
        if let Some(class) = class() {
            add(class, C::Maps, 1);
            add(class, C::MapNs, elapsed_ns(start));
        }
    });
    result
}

fn slept(ms: u32, start: Instant) {
    if let Some(class) = class() {
        add(class, C::Sleeps, 1);
        if ms == 0 {
            add(class, C::ZeroSleeps, 1);
        }
        add(class, C::SleepMs, ms as u64);
        add(class, C::SleepNs, elapsed_ns(start));
    }
}

unsafe extern "system" fn sleep(ms: u32) {
    let start = Instant::now();
    unsafe { original::<SleepFn>(9)(ms) };
    guarded("Sleep hook", (), || slept(ms, start));
}

unsafe extern "system" fn sleep_ex(ms: u32, alertable: i32) -> u32 {
    let start = Instant::now();
    let result = unsafe { original::<SleepExFn>(10)(ms, alertable) };
    guarded("SleepEx hook", (), || slept(ms, start));
    result
}

unsafe extern "system" fn begin_period(ms: u32) -> u32 {
    let result = unsafe { original::<PeriodFn>(11)(ms) };
    guarded("timeBeginPeriod hook", (), || {
        if class().is_some() {
            record(&format!("timeBeginPeriod {ms}"), None);
        }
    });
    result
}

unsafe extern "system" fn end_period(ms: u32) -> u32 {
    let result = unsafe { original::<PeriodFn>(12)(ms) };
    guarded("timeEndPeriod hook", (), || {
        if class().is_some() {
            record(&format!("timeEndPeriod {ms}"), None);
        }
    });
    result
}

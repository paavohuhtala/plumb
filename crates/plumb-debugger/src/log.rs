//! A line log next to the plugin file, `plumb-debugger.log`, each line stamped with the local
//! time. The previous session's log moves to `plumb-debugger.log.1` at launch.

use std::fmt::Arguments;
use std::fs::File;
use std::io::Write;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const FILE: &str = "plumb-debugger.log";

static LOG: Mutex<Option<File>> = Mutex::new(None);
static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The folder the plugin was loaded from, once [`open`] has run.
pub fn plugin_dir() -> Option<&'static Path> {
    DIR.get().map(PathBuf::as_path)
}

pub fn open(module: usize) {
    let mut buffer = [0u16; 1024];
    let length = unsafe { GetModuleFileNameW(module as _, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let module_path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
    if let Some(dir) = module_path.parent() {
        let _ = DIR.set(dir.to_path_buf());
    }
    let path = module_path.with_file_name(FILE);
    rotate(&path, 1);
    if let Ok(file) = File::create(path) {
        *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    }
}

/// Moves `path` to `<path>.1`, replacing the file there, when it holds at least `min_bytes`.
pub fn rotate(path: &Path, min_bytes: u64) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() >= min_bytes) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = std::fs::rename(path, old);
    }
}

pub fn line(args: Arguments) {
    write(LOG.lock().unwrap_or_else(|e| e.into_inner()), args);
}

/// For the exception handler: an exception raised while this thread holds the lock must not
/// deadlock, so the line is dropped instead.
pub fn try_line(args: Arguments) {
    if let Ok(guard) = LOG.try_lock() {
        write(guard, args);
    }
}

fn write(mut guard: std::sync::MutexGuard<Option<File>>, args: Arguments) {
    if let Some(file) = guard.as_mut() {
        let t = local_time();
        let _ = writeln!(
            file,
            "[{:02}:{:02}:{:02}.{:03}] {args}",
            t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        );
        let _ = file.flush();
    }
}

fn local_time() -> windows_sys::Win32::Foundation::SYSTEMTIME {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    }
}

/// The local date and time, `YYYY-MM-DD HH:MM:SS`.
pub fn now() -> String {
    let t = local_time();
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

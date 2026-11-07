//! A line log next to the plugin file, `plumb-debugger.log`.

use std::fmt::Arguments;
use std::fs::File;
use std::io::Write;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::Mutex;

use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows_sys::Win32::System::SystemInformation::GetTickCount;

static LOG: Mutex<Option<File>> = Mutex::new(None);
static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The folder the plugin was loaded from, once [`open`] has run.
pub fn plugin_dir() -> Option<&'static std::path::Path> {
    DIR.get().map(PathBuf::as_path)
}

pub fn open(module: usize) {
    let mut buffer = [0u16; 1024];
    let length = unsafe { GetModuleFileNameW(module as _, buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let module_path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
    if let Some(dir) = module_path.parent() {
        let _ = DIR.set(dir.to_path_buf());
    }
    let path = module_path.with_file_name("plumb-debugger.log");
    if let Ok(file) = File::create(path) {
        *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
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
        let ms = unsafe { GetTickCount() };
        let _ = writeln!(file, "[{:>4}.{:03}] {args}", ms / 1000 % 10_000, ms % 1000);
        let _ = file.flush();
    }
}

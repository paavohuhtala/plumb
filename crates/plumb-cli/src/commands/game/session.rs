//! The scratch user data a game runs on, and a game started for a test run whose teardown is
//! guaranteed: however the run ends, the game is stopped, the scratch folder deleted and the
//! documents folder checked.

use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use serde_json::json;

use super::{Client, Snapshot, changes, running_pipes, snapshot};
use crate::paths;

/// `Plumb/<kind>/<hood>` under the user cache directory: a game's scratch user data.
pub(super) struct Scratch {
    /// `Plumb/<kind>`, resolved.
    root: PathBuf,
    path: PathBuf,
}

impl Scratch {
    pub fn new(kind: &str, hood: &str) -> Result<Self> {
        let root = dirs::cache_dir()
            .context("no cache directory")?
            .join("Plumb")
            .join(kind);
        Self::at(&root, hood)
    }

    /// `<root>/<hood>`, for a hood that is a neighbourhood folder name.
    fn at(root: &Path, hood: &str) -> Result<Self> {
        ensure!(
            paths::is_hood_code(hood),
            "--hood takes a neighbourhood folder name such as N001, not {hood:?}"
        );
        std::fs::create_dir_all(root).with_context(|| format!("creating {}", root.display()))?;
        let root = paths::resolve(root)?;
        let path = root.join(hood);
        Ok(Self { root, path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Deletes the folder, once it is confirmed to resolve to a folder inside its kind's root.
    pub fn clear(&self) -> Result<()> {
        let target = paths::resolve_under(&self.path, &self.root)?;
        match std::fs::remove_dir_all(&target) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error).with_context(|| format!("clearing {}", target.display()))
            }
            _ => Ok(()),
        }
    }

    /// [`clear`](Self::clear), retrying while a game that was just ended still holds files.
    pub fn remove(&self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            match self.clear() {
                Err(_) if Instant::now() < deadline && self.path.exists() => {
                    std::thread::sleep(Duration::from_millis(500))
                }
                result => return result,
            }
        }
    }
}

/// Set once Ctrl+C or a closed console has ended a session's game.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Whether Ctrl+C ended the game; the run then stops waiting and tears down.
pub(super) fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// What a session's teardown found.
#[derive(Default)]
pub(super) struct Teardown {
    /// Files of the documents folder added, changed or removed since the session began, when
    /// the folder could be listed.
    pub documents_changed: Option<Vec<String>>,
    pub errors: Vec<String>,
}

/// A game launched on scratch user data. The launcher, and the game it starts, run in a job
/// object that ends them when it closes, so they also end if this process is killed. Ctrl+C ends
/// the job, and the run unwinds into the teardown. With `keep`, the game and the scratch folder
/// stay, and only the documents folder is checked.
pub(super) struct GameSession {
    scratch: Scratch,
    documents: PathBuf,
    before: Snapshot,
    keep: bool,
    job: Option<job::Job>,
    child: Option<Child>,
    finished: bool,
}

impl GameSession {
    /// Starts a session, listing the documents folder to compare with at the end.
    pub fn new(scratch: Scratch, documents: &Path, keep: bool) -> Result<Self> {
        Ok(Self {
            scratch,
            documents: documents.to_owned(),
            before: snapshot(documents)?,
            keep,
            job: None,
            child: None,
            finished: false,
        })
    }

    pub fn scratch(&self) -> &Scratch {
        &self.scratch
    }

    /// Launches the game, inside the job unless the session keeps it.
    pub fn spawn(&mut self, launch: &mut Process) -> Result<()> {
        let job = match self.keep {
            true => None,
            false => Some(job::Job::kill_on_close().context("creating a job object")?),
        };
        let child = launch.spawn()?;
        // The launcher is assigned right after it starts, long before it gets to start a process
        // of its own, which then joins the job too.
        if let Some(job) = &job {
            let assigned = job.assign(&child);
            self.child = Some(child);
            assigned.context("adding the game to its job object")?;
            job::on_interrupt(job);
        } else {
            self.child = Some(child);
        }
        self.job = job;
        Ok(())
    }

    /// Stops the game and deletes the scratch folder unless the session keeps them, then compares
    /// the documents folder with its listing from the start. Collects every error rather than
    /// stopping at the first.
    pub fn finish(mut self) -> Teardown {
        self.teardown()
    }

    fn teardown(&mut self) -> Teardown {
        let mut teardown = Teardown::default();
        if std::mem::replace(&mut self.finished, true) {
            return teardown;
        }
        if !self.keep {
            if let Err(error) = self.stop() {
                teardown.errors.push(format!("stopping the game: {error:#}"));
            }
            if let Err(error) = self.scratch.remove() {
                teardown.errors.push(format!("{error:#}"));
            }
        }
        match snapshot(&self.documents) {
            Ok(after) => teardown.documents_changed = Some(changes(&self.before, &after)),
            Err(error) => teardown
                .errors
                .push(format!("listing the documents folder again: {error:#}")),
        }
        teardown
    }

    /// Quits the game, and ends it with its job if it doesn't quit within 30 seconds.
    fn stop(&mut self) -> Result<()> {
        if self.child.is_none() {
            return Ok(());
        }
        let mut process = None;
        if !interrupted()
            && let Ok(mut client) = Client::connect(Duration::from_secs(5))
        {
            process = client
                .request(json!({ "cmd": "ping" }))
                .ok()
                .and_then(|r| r["process"].as_u64());
            let _ = client.request(json!({ "cmd": "cheat", "line": "quit" }));
        }
        let quit = wait_until(Duration::from_secs(30), || running_pipes().is_ok_and(|p| p.is_empty()));
        if quit {
            eprintln!("the game quit");
        } else {
            if let Some(job) = &self.job {
                job.terminate();
            }
            if let Some(process) = process {
                let _ = Process::new("taskkill")
                    .args(["/PID", &process.to_string(), "/F"])
                    .status();
            }
            eprintln!("the game didn't quit; ended it");
        }
        if let Some(child) = &mut self.child {
            let ended = wait_until(Duration::from_secs(10), || child.try_wait().is_ok_and(|s| s.is_some()));
            if !ended {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        ensure!(
            wait_until(Duration::from_secs(10), || running_pipes().is_ok_and(|p| p.is_empty())),
            "the game is still running"
        );
        Ok(())
    }
}

impl Drop for GameSession {
    /// A session that wasn't finished, because the run panicked or returned early, still tears
    /// down, and says what it found on stderr.
    fn drop(&mut self) {
        let teardown = self.teardown();
        for error in &teardown.errors {
            eprintln!("teardown: {error}");
        }
        if let Some(changed) = teardown.documents_changed.filter(|c| !c.is_empty()) {
            eprintln!("the documents folder changed: {}", changed.join(", "));
        }
    }
}

/// Polls `done` every 250 ms until it holds or `timeout` passes; returns whether it held.
fn wait_until(timeout: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle as _;
    use std::process::Child;
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;

    use windows_sys::Win32::Foundation::{CloseHandle, FALSE, HANDLE, TRUE};
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject,
    };
    use windows_sys::core::BOOL;

    use super::INTERRUPTED;

    /// A job object that ends its processes when its last handle closes.
    pub struct Job(HANDLE);

    impl Job {
        pub fn kill_on_close() -> std::io::Result<Self> {
            // SAFETY: no security attributes and no name; the handle is checked.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let job = Self(handle);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the job handle is open and `info` is the structure the class names.
            let set = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of_val(&info) as u32,
                )
            };
            if set == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(job)
        }

        pub fn assign(&self, child: &Child) -> std::io::Result<()> {
            // SAFETY: both handles are open for the duration of the call.
            match unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) } {
                0 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            }
        }

        pub fn terminate(&self) {
            // SAFETY: the job handle is open.
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            clear_interrupt(self);
            // SAFETY: the handle is open and owned by this value.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// The job Ctrl+C ends, as its handle's address. The handler ends it under the lock, and a
    /// job is taken out under the lock before its handle closes.
    static ACTIVE: Mutex<Option<usize>> = Mutex::new(None);

    /// Ctrl+C, Ctrl+Break and closing the console end `job` instead of this process, so the run
    /// unwinds and tears down. A second Ctrl+C ends this process.
    pub fn on_interrupt(job: &Job) {
        *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(job.0 as usize);
        // SAFETY: registers a handler with the signature the console calls.
        unsafe { SetConsoleCtrlHandler(Some(handler), TRUE) };
    }

    fn clear_interrupt(job: &Job) {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if *active == Some(job.0 as usize) {
            *active = None;
        }
    }

    unsafe extern "system" fn handler(_event: u32) -> BOOL {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        match active.take() {
            Some(job) => {
                INTERRUPTED.store(true, Ordering::SeqCst);
                eprintln!("interrupted; ending the game");
                // SAFETY: the job's handle stays open while it is in `ACTIVE`, and the lock is held.
                unsafe { TerminateJobObject(job as HANDLE, 1) };
                TRUE
            }
            None => FALSE,
        }
    }
}

#[cfg(not(windows))]
mod job {
    use std::process::Child;

    /// The game runs only on Windows; elsewhere a session has no job.
    pub struct Job;

    impl Job {
        pub fn kill_on_close() -> std::io::Result<Self> {
            Ok(Self)
        }

        pub fn assign(&self, _child: &Child) -> std::io::Result<()> {
            Ok(())
        }

        pub fn terminate(&self) {}
    }

    pub fn on_interrupt(_job: &Job) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_takes_hood_codes_only() {
        let dir = std::env::temp_dir().join(format!("plumb-scratch-{}", std::process::id()));
        let root = dir.join("game-test");
        for bad in [
            "..",
            ".",
            "",
            "N001/..",
            "../N001",
            r"C:\Users",
            r"\\server\share",
            "N01",
        ] {
            assert!(Scratch::at(&root, bad).is_err(), "{bad}");
        }
        let scratch = Scratch::at(&root, "N001").unwrap();
        std::fs::create_dir_all(scratch.path().join("Neighborhoods/N001")).unwrap();
        std::fs::write(dir.join("keep.txt"), "kept").unwrap();
        scratch.clear().unwrap();
        assert!(!scratch.path().exists());
        assert!(root.is_dir() && dir.join("keep.txt").is_file());
        // Clearing a folder that is gone is fine.
        scratch.clear().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn scratch_refuses_to_clear_outside_its_root() {
        let dir = std::env::temp_dir().join(format!("plumb-scratch-out-{}", std::process::id()));
        let root = dir.join("game-test");
        std::fs::create_dir_all(dir.join("documents")).unwrap();
        let mut scratch = Scratch::at(&root, "N001").unwrap();
        for escape in [
            dir.join("documents"),
            root.clone(),
            root.join(".."),
            root.join("N001/../.."),
        ] {
            scratch.path = escape;
            assert!(scratch.clear().is_err(), "{}", scratch.path.display());
        }
        assert!(dir.join("documents").is_dir() && root.is_dir());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

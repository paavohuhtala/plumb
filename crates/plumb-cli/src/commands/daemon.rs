//! `plumb daemon`, `plumb ide` and `plumb mcp`: the daemon that serves the install's indexes to
//! the web UI and agents, and the commands that find it or start it. Design:
//! `docs/ide-design.md#the-daemon`.

use std::path::Path;

use anyhow::Result;
use clap::{Args, Subcommand};
use plumb_server::DaemonFile;

use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// Run the daemon in the foreground: the install's indexes, updated in the background, served
    /// to the web UI and agents on 127.0.0.1 until stopped. Writes the port and session token to a
    /// daemon file next to the game index.
    Run(Run),
    /// Stop the running daemon.
    Stop,
    /// Whether a daemon is running, and its address, process and log file.
    Status(Status),
}

impl Command {
    pub fn run(self, cx: &Context) -> Result<()> {
        match self {
            Self::Run(run) => run.run(cx),
            Self::Stop => stop(cx),
            Self::Status(s) => s.run(cx),
        }
    }
}

#[derive(Args)]
pub struct Run {
    /// Port (default: any free one).
    #[arg(long, default_value_t = 0)]
    port: u16,
}

impl Run {
    pub fn run(self, cx: &Context) -> Result<()> {
        plumb_server::serve(cx.setup()?.clone(), self.port)
    }
}

pub fn stop(cx: &Context) -> Result<()> {
    if !plumb_server::stop(&cx.daemon_file()?)? {
        println!("no daemon running");
    }
    Ok(())
}

#[derive(Args)]
pub struct Status {
    /// Print the daemon file as JSON (port, token, pid, version, build), or `null` when no daemon
    /// runs, for clients that connect to it.
    #[arg(long)]
    json: bool,
}

impl Status {
    fn run(self, cx: &Context) -> Result<()> {
        let path = cx.daemon_file()?;
        let found = DaemonFile::find(&path);
        if self.json {
            println!("{}", serde_json::to_string(&found)?);
            return Ok(());
        }
        print_status(&path, found);
        Ok(())
    }
}

fn print_status(path: &Path, found: Option<DaemonFile>) {
    match found {
        Some(d) => {
            println!("{} (pid {}, plumb {})", d.url("/"), d.pid, d.version);
            println!("log {}", plumb_server::log_path(path).display());
        }
        None => println!("no daemon running ({})", path.display()),
    }
}

/// Open the web UI, starting the daemon if none is running.
#[derive(Args)]
pub struct Ide {
    /// Open the Vite dev server (`pnpm dev` in web/) instead of the daemon's built UI.
    #[arg(long)]
    dev: bool,
    /// Print the address without opening a browser.
    #[arg(long)]
    no_open: bool,
}

impl Ide {
    pub fn run(self, cx: &Context) -> Result<()> {
        open_ide(&cx.daemon_file()?, &|| start_daemon(cx), self.dev, !self.no_open)
    }
}

/// An MCP server on stdio: forwards to the daemon, starting it if none is running.
pub fn mcp(cx: &Context) -> Result<()> {
    plumb_server::proxy_mcp(&cx.daemon_file()?, &|| start_daemon(cx))
}

/// Starts `plumb daemon run` for the same config and index in the background, its output going
/// to the daemon's log file.
pub(crate) fn start_daemon(cx: &Context) -> Result<()> {
    use std::process::{Command, Stdio};
    let daemon = cx.daemon_file()?;
    let log = std::fs::File::create(plumb_server::log_path(&daemon))?;
    // `plumb.exe` next to this one: after an update renamed this running copy aside, that is
    // the new build.
    let exe = std::env::current_exe()?;
    let installed = exe.with_file_name(format!("plumb{}", std::env::consts::EXE_SUFFIX));
    let mut command = Command::new(if installed.is_file() { installed } else { exe });
    command.arg("--config").arg(&cx.config()?.path).args(["daemon", "run"]);
    if let Some(db) = cx.db() {
        command.arg("--db").arg(std::path::absolute(db)?);
    }
    command.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        // Children inherit every inheritable handle, so a daemon started by `plumb mcp` would
        // otherwise hold the client's pipes open after the proxy exits.
        for std_handle in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: plain calls on this process's own standard handles.
            unsafe {
                SetHandleInformation(GetStdHandle(std_handle), HANDLE_FLAG_INHERIT, 0);
            }
        }
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        // Outside the caller's job if it allows that, so the daemon outlives an editor that
        // kills its children's job.
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
        if command.spawn().is_ok() {
            return Ok(());
        }
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    command.spawn()?;
    Ok(())
}

/// Prints the web UI's address with the session token, and opens it in the default browser if
/// `open`.
fn open_ide(daemon: &Path, start: &dyn Fn() -> Result<()>, dev: bool, open: bool) -> Result<()> {
    let found = plumb_server::DaemonFile::find_or_start(daemon, start)?;
    let base = if dev {
        "http://localhost:5173/".to_owned()
    } else {
        found.url("/")
    };
    let url = format!("{base}#token={}", found.token);
    println!("{url}");
    if open {
        #[cfg(windows)]
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .spawn()?;
        #[cfg(not(windows))]
        std::process::Command::new("xdg-open").arg(&url).spawn()?;
    }
    Ok(())
}

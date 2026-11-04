//! `plumb index`, `plumb overrides` and `plumb history` over the indexes directly, and `plumb
//! serve`, `plumb mcp` and `plumb stop` for the daemon.

use std::path::{Path, PathBuf};

use anyhow::Result;
use plumb_db::{IndexPaths, Updated};
use plumb_server::{Setup, text, workspace};

use crate::config::Config;

pub fn setup(config: &Config, db: Option<&Path>) -> Result<Setup> {
    Ok(Setup {
        game_dir: config.game_dir.clone(),
        user_dir: config.user_dir.clone(),
        paths: IndexPaths::new(&config.game_dir, config.user_dir.as_deref(), db)?,
    })
}

fn report(what: &str, db: &Path, updated: &Updated) {
    println!(
        "{what} ({}): read {} packages ({} entries) in {:.0} s, {} unchanged, {} removed",
        db.display(),
        updated.read,
        updated.entries,
        updated.seconds,
        updated.unchanged,
        updated.removed
    );
    for e in updated.errors.iter().take(20) {
        println!("  {e}");
    }
    if updated.errors.len() > 20 {
        println!("  … and {} more errors", updated.errors.len() - 20);
    }
}

pub fn build(setup: &Setup) -> Result<()> {
    let game = workspace::refresh_game(setup)?;
    report("game", &setup.paths.game, &game.updated);
    let roles: Vec<String> = game.totals.packages.iter().map(|(r, n)| format!("{n} {r}")).collect();
    println!(
        "  {} entries, {} distinct contents; packages: {}",
        game.totals.entries,
        game.totals.contents,
        roles.join(", ")
    );
    println!(
        "  pack history: compared {} changed resources, {} changed fields, {:.0} s",
        game.history.pairs, game.history.changes, game.history.seconds
    );
    derived(&game.derived);
    let (Some(user), Some(user_db)) = (workspace::refresh_user(setup)?, &setup.paths.user) else {
        return Ok(());
    };
    report("user content", user_db, &user.updated);
    derived(&user.derived);
    println!(
        "  {} copies of game resources, {} of them identical to the game's; compared {} changed ones, {} changed fields, {:.0} s",
        user.summary.overrides,
        user.summary.identical,
        user.overrides.pairs,
        user.overrides.changes,
        user.overrides.seconds
    );
    println!(
        "  {} keys in more than one package, {} of them with different copies",
        user.summary.shared, user.summary.conflicting
    );
    Ok(())
}

fn derived(d: &plumb_db::Derivation) {
    println!(
        "  derived {} new contents: {} references, {} strings, {:.0} s",
        d.contents, d.refs, d.texts, d.seconds
    );
}

pub fn overrides(setup: &Setup, key: &str, fields: bool) -> Result<()> {
    let index = setup.paths.open()?;
    print!("{}", text::overrides(&workspace::overrides(&index, key, fields)?));
    Ok(())
}

pub fn references(setup: &Setup, key: &str, limit: usize) -> Result<()> {
    let index = setup.paths.open()?;
    print!("{}", text::references(&workspace::references(&index, key, limit)?));
    Ok(())
}

pub fn read(setup: &Setup, key: &str) -> Result<()> {
    let index = setup.paths.open()?;
    print!("{}", text::resource_text(&workspace::read(&index, key)?));
    Ok(())
}

pub fn search(setup: &Setup, query: &str, limit: usize) -> Result<()> {
    let index = setup.paths.open()?;
    print!("{}", text::search(&workspace::search(&index, query, limit)?));
    Ok(())
}

pub fn show_history(setup: &Setup, key: &str, fields: bool) -> Result<()> {
    let index = setup.paths.open()?;
    print!("{}", text::history(&workspace::pack_history(&index, key, fields)?));
    Ok(())
}

/// Starts `plumb serve` for the same config and index in the background, its output going to
/// the daemon's log file.
pub fn start_daemon(config: &Config, setup: &Setup, db: Option<&Path>) -> Result<()> {
    use std::process::{Command, Stdio};
    let daemon = plumb_server::daemon_path(&setup.paths.game);
    let log = std::fs::File::create(plumb_server::log_path(&daemon))?;
    // `plumb.exe` next to this one: after an update renamed this running copy aside, that is
    // the new build.
    let exe = std::env::current_exe()?;
    let installed = exe.with_file_name(format!("plumb{}", std::env::consts::EXE_SUFFIX));
    let mut command = Command::new(if installed.is_file() { installed } else { exe });
    command.arg("--config").arg(&config.path).arg("serve");
    if let Some(db) = db {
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

pub fn daemon_file(setup: &Setup) -> PathBuf {
    plumb_server::daemon_path(&setup.paths.game)
}

/// Prints the web UI's address with the session token, and opens it in the default browser if
/// `open`.
pub fn open_ide(daemon: &Path, start: &dyn Fn() -> Result<()>, dev: bool, open: bool) -> Result<()> {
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

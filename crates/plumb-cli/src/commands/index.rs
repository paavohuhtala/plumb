//! `plumb index`: the game index and the user-content index, built and inspected. An update goes
//! through the workspace's daemon when one runs, so one process writes the indexes and the
//! daemon's views follow.

use std::path::Path;
use std::time::{Duration, SystemTime};

use anyhow::{Result, bail};
use clap::Subcommand;
use plumb_api as api;
use plumb_db::Index;
use plumb_server::{DaemonFile, workspace};

use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// Build or update the game index and the user-content index: every package, its entries and
    /// a hash of every resource's contents, with the fields that changed between packs and those
    /// that installed mods change. A running daemon does it, and its views follow.
    Update,
    /// The index files, when they were last updated and what they hold.
    Status,
}

impl Command {
    pub fn run(self, cx: &Context) -> Result<()> {
        match self {
            Self::Update => update(cx),
            Self::Status => status(cx),
        }
    }
}

fn update(cx: &Context) -> Result<()> {
    let setup = cx.setup()?;
    let daemon = cx.daemon_file()?;
    if let Some(d) = DaemonFile::find(&daemon) {
        return through(&d);
    }
    // Held while writing, so no daemon starts and writes too.
    let _lock = match plumb_server::daemon::Lock::take(&daemon) {
        Ok(lock) => lock,
        // A daemon is starting; it answers once it listens.
        Err(_) => return through(&DaemonFile::find_or_start(&daemon, &|| Ok(()))?),
    };
    let game = workspace::refresh_game(setup)?;
    print(&game.report(setup))?;
    if let Some(user) = workspace::refresh_user(setup)? {
        print(&user.report(setup))?;
    }
    Ok(())
}

/// Updates the indexes through the daemon `d`, after the refresh it is running if any.
fn through(d: &DaemonFile) -> Result<()> {
    println!("updating through the daemon at {}", d.url("/"));
    let mut waited = false;
    let refreshed = loop {
        if let Some(refreshed) = d.refresh()? {
            break refreshed;
        }
        if !waited {
            println!("waiting for the daemon's own update to finish");
            waited = true;
        }
        std::thread::sleep(Duration::from_millis(500));
        while d.status()?.indexing {
            std::thread::sleep(Duration::from_millis(500));
        }
    };
    for layer in &refreshed.layers {
        print(layer)?;
    }
    Ok(())
}

fn print(l: &api::LayerRefreshed) -> Result<()> {
    let what = match l.layer {
        api::Layer::Game => "game",
        api::Layer::User => "user content",
    };
    if let Some(failed) = &l.failed {
        bail!("updating the {what} index ({}): {failed}", l.path);
    }
    println!(
        "{what} ({}): read {} packages ({} entries) in {:.0} s, {} unchanged, {} removed",
        l.path, l.read, l.entries, l.seconds, l.unchanged, l.removed
    );
    for e in l.errors.iter().take(20) {
        println!("  {e}");
    }
    if l.errors.len() > 20 {
        println!("  … and {} more errors", l.errors.len() - 20);
    }
    for note in &l.notes {
        println!("  {note}");
    }
    Ok(())
}

fn status(cx: &Context) -> Result<()> {
    let setup = cx.setup()?;
    let indexes = [
        ("game", Some(&setup.paths.game)),
        ("user content", setup.paths.user.as_ref()),
    ];
    for (what, path) in indexes {
        let Some(path) = path else {
            println!("{what}: no user folder in {}", cx.config()?.path.display());
            continue;
        };
        if !path.exists() {
            println!("{what} ({}): not built yet, see plumb index update", path.display());
            continue;
        }
        let meta = std::fs::metadata(path)?;
        let age = meta
            .modified()
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map_or_else(
                || "at an unknown time".to_owned(),
                |d| format!("{} ago", ago(d.as_secs())),
            );
        println!(
            "{what} ({}): {:.0} MB, updated {age}",
            path.display(),
            meta.len() as f64 / 1e6
        );
        print_totals(path)?;
    }
    Ok(())
}

fn print_totals(path: &Path) -> Result<()> {
    match Index::open(path) {
        Ok(index) => println!("  {}", workspace::totals_note(&index.totals()?)),
        Err(e) if e.is::<plumb_db::IndexNeedsRebuild>() => println!("  {e}"),
        Err(e) => return Err(e),
    }
    Ok(())
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..120 => format!("{seconds} s"),
        120..7200 => format!("{} min", seconds / 60),
        7200..172_800 => format!("{} h", seconds / 3600),
        _ => format!("{} days", seconds / 86_400),
    }
}

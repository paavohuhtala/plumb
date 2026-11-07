//! `plumb index`: the game index and the user-content index, built and inspected without the
//! daemon.

use std::path::Path;
use std::time::SystemTime;

use anyhow::Result;
use clap::Subcommand;
use plumb_db::{Index, Updated};
use plumb_server::workspace;

use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// Build or update the game index and the user-content index: every package, its entries and
    /// a hash of every resource's contents, with the fields that changed between packs and those
    /// that installed mods change.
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
    let game = workspace::refresh_game(setup)?;
    report("game", &setup.paths.game, &game.updated);
    println!("  {}", totals(&game.totals));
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
        match Index::open(path) {
            Ok(index) => println!("  {}", totals(&index.totals()?)),
            Err(e) if e.is::<plumb_db::IndexNeedsRebuild>() => println!("  {e}"),
            Err(e) => return Err(e),
        }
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

fn totals(t: &plumb_db::Totals) -> String {
    let roles: Vec<String> = t.packages.iter().map(|(r, n)| format!("{n} {r}")).collect();
    format!(
        "{} entries, {} distinct contents; packages: {}",
        t.entries,
        t.contents,
        roles.join(", ")
    )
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

fn derived(d: &plumb_db::Derivation) {
    println!(
        "  derived {} new contents: {} references, {} strings, {:.0} s",
        d.contents, d.refs, d.texts, d.seconds
    );
}

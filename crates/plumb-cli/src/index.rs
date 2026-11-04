//! `plumb index`, `plumb overrides` and `plumb history`: the game and user-content indexes and
//! the copies of a key in them.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use plumb_db::{Copy, Index, KeyQuery, Layer, Role, Updated, history, scan_install, scan_user};

use crate::config::Config;

/// Where the indexes are kept: the game's at `--db` or one per install in the user cache
/// directory, user content's next to it, one per user folder.
pub struct Paths {
    pub game: PathBuf,
    pub user: Option<PathBuf>,
}

pub fn paths(config: &Config, explicit: Option<&Path>) -> Result<Paths> {
    let id = |dir: &Path| {
        let dir = dir.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
        plumb_core::hash::crc24(dir.trim_end_matches('/').as_bytes())
    };
    let game = match explicit {
        Some(path) => path.to_owned(),
        None => {
            let cache = dirs::cache_dir().context("no user cache directory")?;
            cache
                .join("plumb")
                .join(format!("game-{:06x}.db", id(&config.game_dir)))
        }
    };
    let user = config.user_dir.as_ref().map(|dir| {
        let name = format!("user-{:06x}.db", id(dir));
        game.with_file_name(name)
    });
    Ok(Paths { game, user })
}

/// The user-content index with the game's beneath it, or the game's alone.
fn open(paths: &Paths) -> Result<Index> {
    match &paths.user {
        Some(user) if user.exists() => {
            let mut index = Index::open(user)?;
            index.attach_game(&paths.game)?;
            Ok(index)
        }
        _ => Index::open(&paths.game),
    }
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

pub fn build(config: &Config, paths: &Paths) -> Result<()> {
    let found = scan_install(&config.game_dir);
    let mut index = Index::open(&paths.game)?;
    report("game", &paths.game, &index.update(&found)?);
    let totals = index.totals()?;
    let roles: Vec<String> = totals.packages.iter().map(|(r, n)| format!("{n} {r}")).collect();
    println!(
        "  {} entries, {} distinct contents; packages: {}",
        totals.entries,
        totals.contents,
        roles.join(", ")
    );
    let diffed = index.diff_history()?;
    println!(
        "  pack history: compared {} changed resources, {} changed fields, {:.0} s",
        diffed.pairs, diffed.changes, diffed.seconds
    );
    drop(index);

    let (Some(user_dir), Some(user_db)) = (&config.user_dir, &paths.user) else {
        return Ok(());
    };
    let found = scan_user(user_dir);
    let mut index = Index::open(user_db)?;
    report("user content", user_db, &index.update(&found)?);
    index.attach_game(&paths.game)?;
    let diffed = index.diff_overrides()?;
    let summary = index.override_summary()?;
    println!(
        "  {} copies of game resources, {} of them identical to the game's; compared {} changed ones, {} changed fields, {:.0} s",
        summary.overrides, summary.identical, diffed.pairs, diffed.changes, diffed.seconds
    );
    println!(
        "  {} keys in more than one package, {} of them with different copies",
        summary.shared, summary.conflicting
    );
    Ok(())
}

fn short(hash: Option<[u8; 16]>) -> String {
    match hash {
        Some(h) => h[..4].iter().map(|b| format!("{b:02x}")).collect(),
        None => "unreadable".to_owned(),
    }
}

/// Field changes shown per copy or version.
const MAX_FIELDS: usize = 40;

fn print_changes(index: &Index, key: &KeyQuery, old: &[u8; 16], new: &[u8; 16]) -> Result<()> {
    match index.diff_contents(key.type_id, old, new)? {
        Some(changes) => {
            let value = |v: &Option<toml::Value>| v.as_ref().map_or_else(|| "–".to_owned(), |v| v.to_string());
            for c in changes.iter().take(MAX_FIELDS) {
                println!("      {} {} → {}", c.path, value(&c.old), value(&c.new));
            }
            if changes.len() > MAX_FIELDS {
                println!("      … and {} more fields", changes.len() - MAX_FIELDS);
            }
        }
        None => println!("      (no fields to compare)"),
    }
    Ok(())
}

pub fn overrides(paths: &Paths, key: &str, show_fields: bool) -> Result<()> {
    let index = open(paths)?;
    let key: KeyQuery = key.parse()?;
    let copies = index.copies(&key)?;
    let live: Vec<&Copy> = copies.iter().filter(|c| c.role == Role::Live).collect();
    if live.is_empty() {
        println!("no live copy");
    }
    for (i, c) in live.iter().enumerate() {
        let below = live[i + 1..].iter().find(|b| b.resource == c.resource);
        let note = match below {
            Some(b) if b.hash == c.hash => "  same as the copy beneath",
            _ => "",
        };
        let wins = if i == 0 { "wins " } else { "     " };
        let place = match c.layer {
            Layer::Game => format!("{} {}", c.pack, c.rel),
            Layer::User => c.rel.clone(),
        };
        let resource = match c.resource {
            0 => String::new(),
            r => format!(" resource {r:08X}"),
        };
        println!("{wins}{place} [{}]{resource}{note}", short(c.hash));
        if show_fields
            && let Some(b) = below
            && let (Some(old), Some(new)) = (b.hash, c.hash)
            && old != new
        {
            print_changes(&index, &key, &old, &new)?;
        }
    }
    let others = copies.iter().filter(|c| c.role != Role::Live).count();
    if others > 0 {
        println!("{others} more copies outside the load order (pack history, locale, save data): plumb history");
    }
    Ok(())
}

pub fn show_history(paths: &Paths, key: &str, show_fields: bool) -> Result<()> {
    let index = open(paths)?;
    let key: KeyQuery = key.parse()?;
    let copies = index.copies(&key)?;
    let mut files: Vec<(&str, u32)> = copies
        .iter()
        .filter(|c| c.role == Role::History)
        .map(|c| (c.rel.as_str(), c.resource))
        .collect();
    files.sort();
    files.dedup();
    if files.is_empty() {
        println!("no pack history: no older pack's copy of a newest-pack-only folder has it");
    }
    for (rel, resource) in files {
        let resource_note = match resource {
            0 => String::new(),
            r => format!(" resource {r:08X}"),
        };
        println!("{rel}{resource_note}");
        let mut previous: Option<[u8; 16]> = None;
        let game: Vec<Copy> = copies.iter().filter(|c| c.layer == Layer::Game).cloned().collect();
        for v in history(&game, rel, resource, &index.packs_with(rel)?) {
            let packs = match v.packs.as_slice() {
                [one] => one.clone(),
                [first, .., last] => format!("{first}–{last}"),
                [] => continue,
            };
            let what = match v.hash {
                Some(_) => short(v.hash),
                None => "absent".to_owned(),
            };
            println!("  {packs:<10} {what}");
            if show_fields && let (Some(old), Some(new)) = (previous, v.hash) {
                print_changes(&index, &key, &old, &new)?;
            }
            previous = v.hash;
        }
    }
    Ok(())
}

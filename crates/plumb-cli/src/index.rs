//! `plumb index`, `plumb overrides` and `plumb history`: the game index and the copies of a key
//! in it.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use plumb_db::{Copy, Index, KeyQuery, Role, history, scan_install};

use crate::config::Config;

/// The game index's file: `--db`, or one per install in the user cache directory.
pub fn db_path(config: &Config, explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.to_owned());
    }
    let install = config
        .game_dir
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('\\', "/");
    let id = plumb_core::hash::crc24(install.trim_end_matches('/').as_bytes());
    let cache = dirs::cache_dir().context("no user cache directory")?;
    Ok(cache.join("plumb").join(format!("game-{id:06x}.db")))
}

pub fn build(config: &Config, db: &Path) -> Result<()> {
    let found = scan_install(&config.game_dir);
    eprintln!("{} packages in {}", found.len(), config.game_dir.display());
    let mut index = Index::open(db)?;
    let updated = index.update(&found)?;
    println!(
        "{}: read {} packages ({} entries) in {:.0} s, {} unchanged, {} removed",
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
    let totals = index.totals()?;
    let roles: Vec<String> = totals.packages.iter().map(|(r, n)| format!("{n} {r}")).collect();
    println!(
        "{} entries, {} distinct contents; packages: {}",
        totals.entries,
        totals.contents,
        roles.join(", ")
    );
    let diffed = index.diff_history()?;
    println!(
        "compared the fields of {} changed resources in pack history: {} field changes, {:.0} s",
        diffed.pairs, diffed.changes, diffed.seconds
    );
    let rel = "Res/Objects/objects.package";
    let counts = index.versions_by_count(rel)?;
    let counts: Vec<String> = counts.iter().map(|(n, keys)| format!("{n}: {keys}")).collect();
    println!("{rel} keys by distinct contents across packs: {}", counts.join(", "));
    Ok(())
}

fn short(hash: Option<[u8; 16]>) -> String {
    match hash {
        Some(h) => h[..4].iter().map(|b| format!("{b:02x}")).collect(),
        None => "unreadable".to_owned(),
    }
}

pub fn overrides(db: &Path, key: &str) -> Result<()> {
    let index = Index::open(db)?;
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
        println!(
            "{wins}{} {} [{}] {}{note}",
            c.pack,
            c.rel,
            short(c.hash),
            if c.resource != 0 {
                format!("resource {:08X}", c.resource)
            } else {
                String::new()
            }
        );
    }
    let others = copies.iter().filter(|c| c.role != Role::Live).count();
    if others > 0 {
        println!("{others} more copies outside the load order (pack history, locale, templates): plumb history");
    }
    Ok(())
}

/// Field changes shown per version.
const MAX_FIELDS: usize = 40;

pub fn show_history(db: &Path, key: &str, show_fields: bool) -> Result<()> {
    let index = Index::open(db)?;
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
        println!(
            "{rel}{}",
            if resource != 0 {
                format!(" resource {resource:08X}")
            } else {
                String::new()
            }
        );
        let mut previous: Option<[u8; 16]> = None;
        for v in history(&copies, rel, resource, &index.packs_with(rel)?) {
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
                match index.diff_contents(key.type_id, &old, &new)? {
                    Some(changes) => {
                        for c in changes.iter().take(MAX_FIELDS) {
                            let value =
                                |v: &Option<toml::Value>| v.as_ref().map_or_else(|| "–".to_owned(), |v| v.to_string());
                            println!("      {} {} → {}", c.path, value(&c.old), value(&c.new));
                        }
                        if changes.len() > MAX_FIELDS {
                            println!("      … and {} more fields", changes.len() - MAX_FIELDS);
                        }
                    }
                    None => println!("      (no fields to compare)"),
                }
            }
            previous = v.hash;
        }
    }
    Ok(())
}

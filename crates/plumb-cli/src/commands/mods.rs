//! `plumb mods`: installs, profiles and the mods they load, through `plumb-mods`, the crate
//! Plumb Launcher runs on ([launcher-mvp.md](../../../../docs/launcher-mvp.md)).

use std::fmt::Write as _;

use anyhow::{Context as _, Result};
use clap::Subcommand;
use plumb_mods::{DigestCache, Install, Profile, ProfileState, Reason, inventory, mod_list};
use serde_json::json;

use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// The installs on this machine.
    Installs {
        #[arg(long)]
        json: bool,
    },
    /// Profiles, with their install.
    Profiles {
        #[arg(long)]
        json: bool,
    },
    /// The packages a profile loads from its user folder, in load order.
    List {
        #[arg(long)]
        json: bool,
    },
    /// A profile's mods, and the groups suggested among its one-package mods.
    Groups {
        #[arg(long)]
        json: bool,
    },
    /// Start the game on a profile.
    Launch,
}

impl Command {
    pub fn run(self, cx: &Context) -> Result<()> {
        let install = install(cx)?;
        let profile = Profile::default_of(&install);
        match self {
            Self::Installs { json } => {
                if json {
                    let value = json!([{
                        "id": install.id,
                        "name": install.name,
                        "game_dir": install.game_dir,
                        "user_dir": install.user_dir,
                        "packs": install.packs.iter().map(|p| p.pack.code).collect::<Vec<_>>(),
                        "executable": install.executable(),
                    }]);
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    let packs: Vec<&str> = install.packs.iter().map(|p| p.pack.code).collect();
                    println!("{}  {}", install.id, install.game_dir.display());
                    println!("  user folder: {}", install.user_dir.display());
                    println!("  packs: {}", packs.join(" "));
                }
            }
            Self::Profiles { json } => {
                if json {
                    let value = json!([{ "id": profile.id.0, "name": profile.name, "install": profile.install, "dev": profile.dev }]);
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    println!("{}  {} ({})", profile.id, profile.name, install.name);
                }
            }
            Self::List { json } => {
                let mut cache = DigestCache::open_default()?;
                let inv = inventory(&profile, &mut cache);
                cache.save()?;
                if json {
                    let value: Vec<_> = inv
                        .packages
                        .iter()
                        .map(|p| {
                            json!({
                                "position": p.position,
                                "path": p.path,
                                "file_name": p.file_name,
                                "digest": p.digest.map(|d| d.to_hex()),
                                "size": p.size,
                                "entries": p.entries,
                                "duplicate_of": p.duplicate_of,
                                "error": p.error,
                            })
                        })
                        .collect();
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    let mut text = String::new();
                    for p in &inv.packages {
                        let digest = p.digest.map_or_else(|| "-".repeat(32), |d| d.to_hex());
                        write!(text, "{:5}  {digest}  {}", p.position, p.rel)?;
                        if let Some(first) = p.duplicate_of {
                            write!(text, "  (same as {first})")?;
                        }
                        if let Some(e) = &p.error {
                            write!(text, "  ({e})")?;
                        }
                        text.push('\n');
                    }
                    print!("{text}");
                }
            }
            Self::Groups { json } => {
                let mut cache = DigestCache::open_default()?;
                let inv = inventory(&profile, &mut cache);
                cache.save()?;
                let state = ProfileState::load(&profile.id)?;
                let list = mod_list(&inv, &state);
                let reason = |r: &Reason| match r {
                    Reason::SameFolder(f) => format!("Same folder: {f}"),
                    Reason::SharedPrefix(p) => format!("Shared prefix: {p}"),
                };
                if json {
                    let value = json!({
                        "mods": list.mods.iter().map(|m| json!({
                            "name": m.name,
                            "packages": m.packages.iter().map(|&i| &inv.packages[i].rel).collect::<Vec<_>>(),
                            "new": m.new,
                        })).collect::<Vec<_>>(),
                        "suggestions": list.suggestions.iter().map(|s| json!({
                            "name": s.name(),
                            "reason": reason(&s.reason),
                            "packages": s.packages.iter().map(|&i| &inv.packages[i].rel).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                    });
                    println!("{}", serde_json::to_string_pretty(&value)?);
                } else {
                    let grouped = list.mods.iter().filter(|m| m.packages.len() > 1).count();
                    println!(
                        "{} mods from {} packages, {grouped} grouped, {} new",
                        list.mods.len(),
                        inv.packages.len(),
                        list.new_count()
                    );
                    println!("{} suggested groups:", list.suggestions.len());
                    for s in &list.suggestions {
                        println!("  {} ({}, {} packages)", s.name(), reason(&s.reason), s.packages.len());
                    }
                }
            }
            Self::Launch => {
                let child = plumb_mods::launch(&install, &profile)?;
                println!("Started the game (process {})", child.id());
            }
        }
        Ok(())
    }
}

/// The install the config names. One per machine until the config lists several.
fn install(cx: &Context) -> Result<Install> {
    let config = cx.config()?;
    let user_dir = config.user_dir.as_ref().context("the config has no user_dir")?;
    Ok(Install::new(&config.game_dir, user_dir))
}

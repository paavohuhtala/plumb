//! `plumb extract`: a game object's group as a source tree that overrides it, made by
//! `plumb_source::workshop`. See `docs/formats/source-tree.md#extract-and-clone`; cloning is in
//! `clone.rs`.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use clap::Args;
use plumb_core::Package;
use plumb_source::workshop::{self, Error};
use plumb_source::{ColourOptions, PackageSymbols};

use crate::commands::parse_hex;
use crate::config::Config;
use crate::context::Context;

/// Extract a game object's group from objects.package into a source tree that overrides it.
#[derive(Args)]
pub struct Extract {
    /// Text to find in object names (OBJD filename or catalog name).
    query: String,
    /// Folder to create (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// The object's group (hex), when several objects match.
    #[arg(long, value_parser = parse_hex)]
    group: Option<u32>,
    /// Also extract the object's semi-global group. Building it overrides that semi-global for
    /// every object that uses it.
    #[arg(long)]
    semiglobal: bool,
}

impl Extract {
    pub fn run(self, cx: &Context) -> Result<()> {
        cx.check_output(&self.out)?;
        let game = Package::open(cx.config()?.objects_package()?)?;
        let symbols = PackageSymbols::new(&game);
        let extracted = workshop::extract(&game, &symbols, &self.query, self.group, self.semiglobal)
            .map_err(|e| refused(e, "be more specific or pass --group"))?;
        extracted.tree.write(&self.out)?;
        println!(
            "extracted {} (group 0x{:08X}{}) to {}: {} files",
            extracted.object.name(),
            extracted.object.group,
            if extracted.groups.len() > 1 {
                " and its semi-global"
            } else {
                ""
            },
            self.out.display(),
            extracted.tree.files.len()
        );
        Ok(())
    }
}

/// The game's objects.package and colour options, which the workshop works against.
pub fn open_game(config: &Config) -> Result<(Package, ColourOptions)> {
    let package = Package::open(config.objects_package()?)?;
    let colours = workshop::colour_options(&config.game_dir)?;
    Ok((package, colours))
}

/// A workshop refusal as the CLI reports it: for an ambiguous query, the matches listed first and
/// `hint` on narrowing it down.
pub fn refused(e: Error, hint: &str) -> anyhow::Error {
    let Error::Ambiguous { matches, .. } = &e else {
        return e.into();
    };
    for o in matches.iter().take(30) {
        eprintln!("  0x{:08X} group 0x{:08X}  {}", o.guid, o.group, o.titles.join(" / "));
    }
    if matches.len() > 30 {
        eprintln!("  … and {} more", matches.len() - 30);
    }
    anyhow!("{e}; {hint}")
}

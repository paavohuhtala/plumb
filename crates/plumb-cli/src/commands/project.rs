//! `plumb unpack`, `plumb build` and `plumb set`: source trees and the packages built from them.
//! See `docs/formats/source-tree.md`.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use clap::Args;
use plumb_core::Package;
use plumb_source::{self as source, PackageSymbols};

use crate::context::Context;

/// Unpack a package into a source tree: a folder per group, BHAVs as `.sasm`, other resources as
/// TOML or raw files.
#[derive(Args)]
pub struct Unpack {
    package: PathBuf,
    /// Folder to create (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// Resolve names against the package only, not also the game's objects.package.
    #[arg(long)]
    no_game_names: bool,
}

impl Unpack {
    pub fn run(self, cx: &Context) -> Result<()> {
        let package = Package::open(&self.package)?;
        let game = if self.no_game_names {
            None
        } else {
            Some(Package::open(cx.config()?.objects_package()?)?)
        };
        let base = game.as_ref().map(|g| PackageSymbols::new(g));
        let unpacked = source::unpack(&package, base.as_ref())?;
        unpacked.tree.write(&self.out)?;
        println!(
            "wrote {} files to {}: {} BHAVs as .sasm, {} resources as TOML",
            unpacked.tree.files.len(),
            self.out.display(),
            unpacked.sasm,
            unpacked.toml
        );
        if unpacked.english_only > 0 {
            println!(
                "{} model, animation and other name tables keep only US English, the language the game reads them in",
                unpacked.english_only
            );
        }
        for (key, why) in &unpacked.kept_raw {
            println!("kept {key} raw: {why}");
        }
        Ok(())
    }
}

/// Build a package from a source tree.
#[derive(Args)]
pub struct Build {
    source: PathBuf,
    /// Package to write.
    #[arg(short, long)]
    out: PathBuf,
}

impl Build {
    pub fn run(self, cx: &Context) -> Result<()> {
        let dir = &self.source;
        let tree = source::SourceTree::read(dir)?;
        let manifest = source::Manifest::of(&tree)?;
        let game = if manifest.names == source::Names::Game || manifest.omit_unchanged {
            Some(Package::open(cx.config()?.objects_package()?)?)
        } else {
            None
        };
        let base = game.as_ref().map(|g| PackageSymbols::new(g));
        let (writer, report) = source::build(&tree, base.as_ref())?;
        std::fs::write(&self.out, writer.write()?)?;
        for (path, text) in &report.sidecars {
            let path = dir.join(path);
            match text {
                Some(text) => std::fs::write(&path, text)?,
                None => std::fs::remove_file(&path)?,
            }
        }
        for (sidecar, key, name) in &report.allocated {
            println!(
                "allocated {} 0x{:04X} for {name:?}, recorded in {sidecar}",
                key.type_id, key.instance
            );
        }
        match report.omitted {
            0 => println!("wrote {}", self.out.display()),
            n => println!(
                "wrote {}, leaving out {n} resources identical to the game's",
                self.out.display()
            ),
        }
        Ok(())
    }
}

/// Set or remove one value in a source tree's TOML file, keeping the rest of the file as it is.
#[derive(Args)]
pub struct Set {
    file: PathBuf,
    /// The value's key, such as `price` or `interaction[2].flags`.
    key: String,
    /// The new value in TOML: `120`, `'"Lamp"'`, `'["adults"]'`.
    #[arg(required_unless_present = "remove")]
    value: Option<String>,
    /// Remove the key instead.
    #[arg(long, conflicts_with = "value")]
    remove: bool,
}

impl Set {
    pub fn run(self) -> Result<()> {
        let file = &self.file;
        let text = std::fs::read_to_string(file)?;
        let name = file.display().to_string();
        let edited = source::set_field(&name, &text, &self.key, self.value.as_deref())?.apply(&text);
        // The file's place in its tree says which form it is.
        let path = name.replace('\\', "/");
        source::check_file(&path, edited.as_bytes()).with_context(|| format!("{name} is left as it was"))?;
        std::fs::write(file, edited)?;
        Ok(())
    }
}

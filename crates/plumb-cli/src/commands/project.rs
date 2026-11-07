//! `plumb unpack`, `plumb build`, `plumb check`, `plumb convert` and `plumb set`: source trees
//! and the packages built from them.
//! See `docs/formats/source-tree.md`.

use std::path::PathBuf;

use anyhow::{Context as _, Result};
use clap::Args;
use plumb_core::Package;
use plumb_source::{self as source, PackageSymbols};

use crate::commands::clone;
use crate::context::Context;

/// Unpack a package into a source tree: a folder per group, BHAVs as `.sasm` (or `.sima`), other
/// resources as TOML or raw files.
#[derive(Args)]
pub struct Unpack {
    package: PathBuf,
    /// Folder to create (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// Resolve names against the package only, not also the game's objects.package.
    #[arg(long)]
    no_game_names: bool,
    /// Write each BHAV that builds back to an equivalent tree as `.sima`.
    #[arg(long)]
    sima: bool,
}

impl Unpack {
    pub fn run(self, cx: &Context) -> Result<()> {
        cx.check_output(&self.out)?;
        let package = Package::open(&self.package)?;
        let game = if self.no_game_names {
            None
        } else {
            Some(Package::open(cx.config()?.objects_package()?)?)
        };
        let base = game.as_ref().map(|g| PackageSymbols::new(g));
        let compiler = self.sima.then_some(&sima_source::Compiler as &dyn source::sima::Sima);
        let unpacked = source::unpack(
            &package,
            &source::UnpackOptions {
                base: base.as_ref(),
                groups: None,
                sima: compiler,
            },
        )?;
        unpacked.tree.write(&self.out)?;
        let sima = match self.sima {
            true => format!(", {} as .sima", unpacked.sima),
            false => String::new(),
        };
        println!(
            "wrote {} files to {}: {} BHAVs as .sasm{sima}, {} resources as TOML or text",
            unpacked.tree.files.len(),
            self.out.display(),
            unpacked.sasm,
            unpacked.toml
        );
        for (key, why) in &unpacked.kept_sasm {
            println!("kept {key} as .sasm: {why}");
        }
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

/// The game's objects.package, if a tree's manifest or a folder that inherits needs it.
fn game_for(tree: &source::SourceTree, cx: &Context) -> Result<Option<Package>> {
    let manifest = source::Manifest::of(tree)?;
    Ok(
        if manifest.names == source::Names::Game || manifest.omit_unchanged || clone::inherits(tree) {
            Some(Package::open(cx.config()?.objects_package()?)?)
        } else {
            None
        },
    )
}

/// The game's colour options, if a folder of the tree inherits.
fn colours_for(tree: &source::SourceTree, cx: &Context) -> Result<Option<source::ColourOptions>> {
    Ok(match clone::inherits(tree) {
        true => Some(clone::colour_options(cx.config()?)?),
        false => None,
    })
}

/// What a build copied in from bases, and its warnings.
fn print_inherited(report: &source::BuildReport) {
    if report.inherited > 0 {
        println!(
            "inherited {} resources, {} of them colour options",
            report.inherited, report.recolored
        );
    }
    for w in &report.warnings {
        println!("warning: {w}");
    }
}

impl Build {
    pub fn run(self, cx: &Context) -> Result<()> {
        let dir = &self.source;
        cx.check_output(&self.out)?;
        let tree = source::SourceTree::read(dir)?;
        let game = game_for(&tree, cx)?;
        let base = game.as_ref().map(|g| PackageSymbols::new(g));
        let colours = colours_for(&tree, cx)?;
        let options = source::BuildOptions {
            base: base.as_ref(),
            sima: Some(&sima_source::Compiler),
            colours: colours.as_ref(),
        };
        let (writer, report) = source::build(&tree, &options)?.package(base.as_ref())?;
        std::fs::write(&self.out, writer.write()?)?;
        print_inherited(&report);
        if !report.sidecars.is_empty() {
            cx.check_output(dir)?;
        }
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

/// Check a source tree: build it without writing a package, and report its problems.
#[derive(Args)]
pub struct Check {
    source: PathBuf,
}

impl Check {
    pub fn run(self, cx: &Context) -> Result<()> {
        let tree = source::SourceTree::read(&self.source)?;
        let game = game_for(&tree, cx)?;
        let base = game.as_ref().map(|g| PackageSymbols::new(g));
        let colours = colours_for(&tree, cx)?;
        let options = source::BuildOptions {
            base: base.as_ref(),
            sima: Some(&sima_source::Compiler),
            colours: colours.as_ref(),
        };
        let built = source::build(&tree, &options)?;
        print_inherited(&built.report);
        let sima = built.origin.values().filter(|p| p.ends_with(".sima")).count();
        println!(
            "{} builds: {} resources, {sima} trees from .sima",
            self.source.display(),
            built.resources.len()
        );
        let resources = source::sima::Map(&built.resources);
        let symbols = PackageSymbols::layered(&resources, base.as_ref());
        for g in sima_source::yielding_guards(&resources, &symbols) {
            let file = built.origin.get(&g.ttab).copied().unwrap_or_default();
            let text = String::from_utf8_lossy(tree.files.get(file).map_or(&[][..], |d| d.as_slice()));
            let message = format!(
                "the guard 0x{:04X} may yield, and the game runs guards at once: error 1105",
                g.guard
            );
            let key = format!("interaction[{}].guard", g.interaction);
            println!("warning: {}", source::Diagnostic::at_key(file, &text, &key, message));
        }
        Ok(())
    }
}

/// Convert a source tree's `.sasm` files to `.sima`, each where its tree builds back to an
/// equivalent one; the rest stay `.sasm`.
#[derive(Args)]
pub struct Convert {
    source: PathBuf,
    /// Files or folders of the tree to convert, relative to it (default: all).
    paths: Vec<String>,
}

impl Convert {
    pub fn run(self, cx: &Context) -> Result<()> {
        let dir = &self.source;
        cx.check_output(dir)?;
        let mut tree = source::SourceTree::read(dir)?;
        let before = tree.files.clone();
        let game = game_for(&tree, cx)?;
        let base = game.as_ref().map(|g| PackageSymbols::new(g));
        let paths: Vec<String> = self.paths.iter().map(|p| p.replace('\\', "/")).collect();
        let paths = (!paths.is_empty()).then_some(paths.as_slice());
        let converted = sima_source::convert(&mut tree, base.as_ref(), paths)?;
        for path in before.keys().filter(|p| !tree.files.contains_key(*p)) {
            std::fs::remove_file(dir.join(path))?;
        }
        for (path, data) in &tree.files {
            if before.get(path) != Some(data) {
                std::fs::write(dir.join(path), data)?;
            }
        }
        println!("converted {} trees to .sima", converted.sima.len());
        for (key, why) in &converted.kept {
            println!("kept {key} as .sasm: {why}");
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
    pub fn run(self, cx: &Context) -> Result<()> {
        let file = &self.file;
        cx.check_output(file)?;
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

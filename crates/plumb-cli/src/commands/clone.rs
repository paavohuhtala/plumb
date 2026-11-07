//! `plumb clone`, `plumb fork` and `plumb revert`: objects that inherit from a game object, and
//! the parts they take over, made by `plumb_source::workshop`. Design: `docs/object-cloning.md`;
//! format: `docs/formats/source-tree.md#inheritance`.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};
use clap::Args;
use plumb_core::Package;
use plumb_core::install::packages_in_scan_order;
use plumb_source::workshop::{self, Base, CloneOptions, Game, RevertTarget, TakenGuids};
use plumb_source::{MANIFEST, PackageSymbols, Recolors, SourceTree, inherit};

use crate::commands::parse_hex;
use crate::commands::workshop::{open_game, refused};
use crate::context::Context;

/// Clone a game object: a new object, with its own GUIDs and name, that inherits everything else
/// from it until a part is forked.
#[derive(Args)]
pub struct Clone {
    /// The base: text to find in object names (OBJD filename or catalog name), a
    /// `plumb:object/<guid>` URI, or a source tree holding one object, whose edits come along.
    object: String,
    /// Folder of the new source tree (must not exist or be empty).
    #[arg(short, long)]
    out: PathBuf,
    /// The clone's name: OBJD filename and catalog name.
    #[arg(long)]
    name: String,
    /// Catalog description.
    #[arg(long)]
    description: Option<String>,
    /// GUID of the lead tile (hex); by default derived from the name.
    #[arg(long, value_parser = parse_hex)]
    guid: Option<u32>,
    /// The base's group (hex), when several objects match.
    #[arg(long, value_parser = parse_hex)]
    group: Option<u32>,
    /// Which of the base's colour options the clone gets: all, default or none.
    #[arg(long, default_value = "all", value_parser = parse_recolors)]
    recolors: Recolors,
    /// Fork every part at creation instead of inheriting it: the same package, all of it in files.
    #[arg(long)]
    deep: bool,
}

fn parse_recolors(s: &str) -> Result<Recolors, String> {
    Recolors::parse(s).ok_or_else(|| "all, default or none".to_owned())
}

impl Clone {
    pub fn run(self, cx: &Context) -> Result<()> {
        cx.check_output(&self.out)?;
        let (package, colours) = open_game(cx.config()?)?;
        let symbols = PackageSymbols::new(&package);
        let game = Game {
            package: &package,
            symbols: &symbols,
            colours: &colours,
            sima: Some(&sima_source::Compiler),
        };
        let tree;
        let base = if let Some(guid) = self.object.strip_prefix("plumb:object/") {
            Base::Guid(parse_hex(guid).context("a GUID in hex")?)
        } else if Path::new(&self.object).join(MANIFEST).is_file() {
            tree = SourceTree::read(Path::new(&self.object))?;
            Base::Tree(&tree)
        } else {
            Base::Named {
                query: &self.object,
                group: self.group,
            }
        };
        let options = CloneOptions {
            base,
            name: &self.name,
            description: self.description.as_deref(),
            guid: self.guid,
            recolors: self.recolors,
            deep: self.deep,
        };
        let made = workshop::clone(&game, &options, &|| taken_guids(cx))
            .map_err(|e| refused(e, "be more specific, pass --group or plumb:object/<guid>"))?;
        made.cloned.tree.write(&self.out)?;
        for tile in &made.tiles {
            println!(
                "OBJD 0x{:04X} 0x{:08X} → 0x{:08X} {}",
                tile.base.instance, tile.base.guid, tile.guid, tile.name
            );
        }
        let report = &made.report;
        println!(
            "cloned {} (group 0x{:08X}) into {} as {:?}: {} files, {} resources inherited, {} colour options",
            made.tiles[0].base.filename,
            made.base_group,
            self.out.display(),
            self.name,
            made.cloned.tree.files.len(),
            report.inherited,
            report.recolored
        );
        for w in &report.warnings {
            println!("warning: {w}");
        }
        Ok(())
    }
}

/// Fork inherited parts of a clone or override into files of its folder, to edit them there.
#[derive(Args)]
pub struct Fork {
    /// The group folder that inherits.
    folder: PathBuf,
    /// Parts to fork: `TYPE/INSTANCE` (`TTAB/81`) or a tree's name.
    #[arg(required_unless_present = "all")]
    resources: Vec<String>,
    /// Fork every part still inherited: the clone becomes deep.
    #[arg(long, conflicts_with = "resources")]
    all: bool,
}

impl Fork {
    pub fn run(self, cx: &Context) -> Result<()> {
        let (root, folder) = tree_root(&self.folder)?;
        cx.check_output(&root)?;
        let tree = SourceTree::read(&root)?;
        let (package, colours) = open_game(cx.config()?)?;
        let symbols = PackageSymbols::new(&package);
        let game = Game {
            package: &package,
            symbols: &symbols,
            colours: &colours,
            sima: Some(&sima_source::Compiler),
        };
        let forked = workshop::fork(&game, &tree, &folder, &self.resources, self.all, &|| taken_guids(cx))?;
        if forked.keys.is_empty() {
            println!("nothing left to fork");
            return Ok(());
        }
        for (path, data) in &forked.files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(&file, data)?;
        }
        for key in &forked.keys {
            println!("forked {}", inherit::resource_token(key.type_id, key.instance));
        }
        for path in forked.files.keys() {
            println!("wrote {path}; `plumb revert` it to inherit it again");
        }
        Ok(())
    }
}

/// Revert forked parts: delete their files, so the part is inherited again. In a tree that
/// overrides the game (`plumb extract`), the game's copy comes back.
#[derive(Args)]
pub struct Revert {
    /// Files of a source tree, or with `--folder`, parts (`TYPE/INSTANCE` or a tree's name).
    targets: Vec<String>,
    /// The group folder the parts are in.
    #[arg(long)]
    folder: Option<PathBuf>,
}

impl Revert {
    pub fn run(self, cx: &Context) -> Result<()> {
        let (package, colours) = open_game(cx.config()?)?;
        let symbols = PackageSymbols::new(&package);
        let game = Game {
            package: &package,
            symbols: &symbols,
            colours: &colours,
            sima: Some(&sima_source::Compiler),
        };
        for target in &self.targets {
            let (root, path, part) = match &self.folder {
                Some(folder) if !Path::new(target).is_file() => {
                    let (root, folder) = tree_root(folder)?;
                    (root, folder, Some(target.as_str()))
                }
                _ => {
                    let (root, file) = tree_root(Path::new(target))?;
                    (root, file, None)
                }
            };
            let target = match part {
                Some(part) => RevertTarget::Part { folder: &path, part },
                None => RevertTarget::File(&path),
            };
            cx.check_output(&root)?;
            let tree = SourceTree::read(&root)?;
            let reverted = workshop::revert(&game, &tree, target)?;
            for (file, data) in &reverted.write {
                std::fs::write(root.join(file), data)?;
            }
            for file in &reverted.delete {
                std::fs::remove_file(root.join(file)).with_context(|| format!("deleting {file}"))?;
            }
            for file in &reverted.reverted {
                println!("reverted {file}");
            }
        }
        Ok(())
    }
}

/// The source tree `path` is in (the nearest folder above with a `package.toml`), and `path`
/// relative to it with `/` separators.
fn tree_root(path: &Path) -> Result<(PathBuf, String)> {
    let path = std::path::absolute(path)?;
    let root = path
        .ancestors()
        .find(|d| d.join(MANIFEST).is_file())
        .with_context(|| format!("{} is not in a source tree (no {MANIFEST} above it)", path.display()))?;
    let rel = path.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
    let rel = if path.is_dir() && !rel.is_empty() {
        format!("{rel}/")
    } else {
        rel
    };
    Ok((root.to_path_buf(), rel))
}

/// GUIDs in use, from the index: the game's, and user content's with each object's filename.
/// Packages in Downloads the index doesn't hold as they are now are read, and without an index
/// all of them are. The workshop checks the game's objects.package itself.
fn taken_guids(cx: &Context) -> Result<TakenGuids> {
    let downloads = cx.config()?.downloads_dir().filter(|d| d.is_dir());
    let downloads = downloads.map_or_else(Vec::new, |d| packages_in_scan_order(&d, &[]));
    let indexed = cx.setup().and_then(|s| {
        let index = s.paths.open()?;
        Ok((index.taken_guids()?, index.unindexed(&downloads)?))
    });
    let (mut taken, unread) = indexed.unwrap_or_else(|_| (TakenGuids::default(), downloads));
    for path in unread {
        if let Ok(package) = Package::open(&path) {
            taken.insert_objds(&package, false);
        }
    }
    Ok(taken)
}

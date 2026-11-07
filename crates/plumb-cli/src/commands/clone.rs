//! `plumb clone`, `plumb fork` and `plumb revert`: objects that inherit from a game object, and
//! the parts they take over, made by `plumb_source::workshop`. Design: `docs/object-cloning.md`;
//! format: `docs/formats/source-tree.md#inheritance`.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use plumb_api as api;
use plumb_server::cloning::{self, Env, text};

use crate::commands::parse_hex;
use crate::context::Context;

/// The shared layer over the CLI's setup, writing where `Context::check_output` allows.
fn env(cx: &Context) -> Result<Env<'_>> {
    Ok(Env::new(cx.setup()?, |path| cx.check_output(path)))
}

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
    recolors: api::RecolorsChoice,
    /// Fork every part at creation instead of inheriting it: the same package, all of it in files.
    #[arg(long)]
    deep: bool,
    /// List the files without writing them.
    #[arg(long)]
    dry_run: bool,
}

fn parse_recolors(s: &str) -> Result<api::RecolorsChoice, String> {
    s.parse().map_err(|_| "all, default or none".to_owned())
}

impl Clone {
    pub fn run(self, cx: &Context) -> Result<()> {
        let hex = |value: u32| format!("{value:X}");
        let request = api::CloneRequest {
            base: self.object,
            out: self.out.to_string_lossy().into_owned(),
            name: self.name,
            description: self.description,
            guid: self.guid.map(hex),
            group: self.group.map(hex),
            recolors: self.recolors,
            deep: self.deep,
            dry_run: self.dry_run,
        };
        print!("{}", text::clone_plan(&cloning::plan_clone(&env(cx)?, &request)?));
        Ok(())
    }
}

/// Fork inherited parts of a clone or override into files of its folder, to edit them there.
#[derive(Args)]
pub struct Fork {
    /// The group folder that inherits, to fork its parts; or a source tree's root (which may be
    /// new) to fork the game's resources by key into folders that override their groups.
    folder: PathBuf,
    /// Parts to fork: `TYPE/INSTANCE` (`TTAB/81`) or a tree's name; keys (`BHAV/7FD46CD0/105`) for
    /// a tree's root.
    #[arg(required_unless_present = "all")]
    resources: Vec<String>,
    /// Fork every part still inherited: the clone becomes deep.
    #[arg(long, conflicts_with = "resources")]
    all: bool,
    /// List the files without writing them.
    #[arg(long)]
    dry_run: bool,
}

impl Fork {
    pub fn run(self, cx: &Context) -> Result<()> {
        let request = api::ForkRequest {
            folder: self.folder.to_string_lossy().into_owned(),
            resources: self.resources,
            all: self.all,
            dry_run: self.dry_run,
        };
        print!("{}", text::plan(&cloning::plan_fork(&env(cx)?, &request)?, "fork"));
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
    /// List the files without deleting them.
    #[arg(long)]
    dry_run: bool,
}

impl Revert {
    pub fn run(self, cx: &Context) -> Result<()> {
        let request = api::RevertRequest {
            paths: self.targets,
            folder: self.folder.map(|f| f.to_string_lossy().into_owned()),
            dry_run: self.dry_run,
        };
        print!("{}", text::plan(&cloning::plan_revert(&env(cx)?, &request)?, "revert"));
        Ok(())
    }
}

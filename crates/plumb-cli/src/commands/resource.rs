//! `plumb resource`: one resource in the effective view of the game and installed mods, read from
//! the indexes. Each command prints what the MCP tool of the same name answers, from the same
//! renderer, or with `--json` the `plumb-api` type the daemon's route returns.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use clap::{Args, Subcommand};
use plumb_core::Package;
use plumb_db::{GroupQuery, KeyQuery};
use plumb_resources::str::DEFAULT_LANGUAGE;
use plumb_server::catalog::{self, Catalog, Sort};
use plumb_server::entity::{self, CallLimits, Direction};
use plumb_server::{source, text, workspace};
use plumb_source::{Form, LOCAL_GROUP, Layout, PackageSymbols};

use super::Out;
use crate::context::Context;

#[derive(Args)]
pub struct Resource {
    /// Print the `plumb-api` answer as JSON, the type the daemon's route returns.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

impl Resource {
    pub fn run(self, cx: &Context) -> Result<()> {
        self.command.run(cx, Out { json: self.json })
    }
}

#[derive(Subcommand)]
pub enum Command {
    /// The text form of a resource, with names from context: BHAVs as `.sasm`, other coding
    /// resources as TOML.
    Read {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `BHAV/7FD46CD0/105`.
        key: String,
        /// Read the resource from this package file instead, with names from the package alone.
        #[arg(long)]
        package: Option<PathBuf>,
        /// For a tree: `sima`, `sasm` or `sasm_exact`. Without it, the text form `unpack` writes.
        #[arg(long)]
        syntax: Option<String>,
        /// For a shared tree: the group of the object running it, in hex. Without it, the tree is
        /// read for all its users.
        #[arg(long)]
        owner: Option<String>,
    },
    /// A BHAV decompiled to Sima, with names from context.
    Decompile {
        /// `BHAV/GROUP/INSTANCE` in hex, e.g. `BHAV/7FD46CD0/119`.
        key: String,
        /// Read the tree from this package file instead, with names from the package alone.
        #[arg(long)]
        package: Option<PathBuf>,
        /// Stop at this decompiler level: 1 is structured code over raw slots, 2 adds variables.
        #[arg(long)]
        level: Option<u8>,
    },
    /// What a resource refers to and the loaded resources referring to it.
    #[command(visible_alias = "refs")]
    References {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `BHAV/7FD46CD0/105`.
        key: String,
        /// Most referrers to list.
        #[arg(long, default_value_t = 200)]
        limit: usize,
    },
    /// The live copies of a resource in the game and user content, the winning one first.
    Overrides {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `BHAV/7FD46CD0/2042`.
        key: String,
        /// Also the fields each copy changes in the one beneath it.
        #[arg(long)]
        fields: bool,
    },
    /// A resource's versions across the packs' copies of the folders the game reads from the
    /// newest pack only.
    History {
        /// `TYPE/GROUP/INSTANCE[/RESOURCE]` in hex, e.g. `OBJD/7F03B3AF/41A7`.
        key: String,
        /// Also the fields that changed from version to version.
        #[arg(long)]
        fields: bool,
    },
    /// A summary of an object, a tree, a library or any other resource.
    Resolve {
        /// `plumb:object/<GUID>`, `plumb:tree/<GROUP>/<INSTANCE>`, `plumb:library/<GROUP>` or a key,
        /// e.g. `OBJD/7F03B3AF/41A7`.
        uri: String,
        /// Most callers and runs of a tree to list.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// The trees calling a tree, and theirs, with the interactions and hooks running each.
    Callers {
        /// A BHAV key or `plumb:tree/<GROUP>/<INSTANCE>`.
        key: String,
        /// Levels to follow.
        #[arg(long, default_value_t = 3)]
        depth: u32,
    },
    /// The trees a tree calls, and theirs.
    Callees {
        /// A BHAV key or `plumb:tree/<GROUP>/<INSTANCE>`.
        key: String,
        /// Levels to follow.
        #[arg(long, default_value_t = 3)]
        depth: u32,
    },
    /// The Buy and Build mode categories with their object counts and paths.
    Catalog,
    /// The loaded objects in a catalog category and its subcategories.
    Objects {
        /// A path from `catalog`, e.g. `buy/seating`; `none` for objects outside the catalog;
        /// every object if left out.
        #[arg(default_value = "")]
        category: String,
        /// `name`, `price` or `pack`.
        #[arg(long, default_value = "name")]
        sort: Sort,
        /// Descending.
        #[arg(long)]
        desc: bool,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Most objects to list.
        #[arg(long, default_value_t = 100)]
        limit: usize,
        /// Only the objects using this library: a group in hex or `plumb:library/<GROUP>`.
        #[arg(long)]
        library: Option<String>,
    },
    /// The semi-global libraries, the global group first, with their tree and object counts.
    Libraries,
    /// The mods installed in the game folder: the game packages that aren't Maxis's, by mod
    /// where it is known, with the signals behind each verdict.
    #[command(alias = "game_mods")]
    GameMods,
    /// A texture (TXTR) as a PNG file.
    Image {
        /// A TXTR key, e.g. `TXTR/1C0532FA/FF9696D7/D14C2A38`.
        key: String,
        /// The mip level, 0 the full size.
        #[arg(long, default_value_t = 0)]
        mip: usize,
        /// Where to write the PNG.
        #[arg(short, long)]
        out: PathBuf,
    },
    /// The game's Lua engine API: functions whose name, namespace or class contains `query`.
    Lua {
        query: String,
        /// Most functions to list.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Annotate decompiled code: a comment on a node, or a name or type for a variable.
    Annotate {
        /// `plumb:tree/<GROUP>/<INSTANCE>#n15` for a node, `#local[0]@n4` for a variable.
        address: String,
        /// `comment`, `name` or `type`.
        field: String,
        /// The text; without it the annotation is removed.
        value: Option<String>,
    },
    /// Find loaded resources by key, GUID, name or string text.
    Search {
        text: String,
        /// Most names and most strings to list, or with `--kind` most hits.
        #[arg(long, default_value_t = 50)]
        limit: usize,
        /// Only hits of this kind (`tree`, `object`, `string`, …), a page at a time.
        #[arg(long)]
        kind: Option<plumb_api::SearchKind>,
        /// With `--kind`: the hits to skip.
        #[arg(long, default_value_t = 0)]
        offset: usize,
    },
    /// The neighbourhoods: `hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`,
    /// `lot`, `save-check`.
    #[command(flatten)]
    Saves(super::saves::Command),
}

impl Command {
    fn run(self, cx: &Context, out: Out) -> Result<()> {
        if let Self::Saves(c) = self {
            return c.run(cx, out);
        }
        if out.json && matches!(self, Self::Decompile { .. } | Self::Image { .. }) {
            bail!("decompile and image have no JSON form");
        }
        if let Self::Read {
            key,
            package: Some(package),
            ..
        } = &self
        {
            if out.json {
                bail!("--json reads from the indexes; with --package, read prints text only");
            }
            return read_package(package, key);
        }
        if let Self::Lua { query, limit } = &self {
            return out.print(&plumb_server::lua::search_api(query, *limit), |_| {
                plumb_server::lua::search(query, *limit)
            });
        }
        if let Self::Decompile { key, package, level } = &self {
            return decompile(cx, key, package.as_deref(), level.unwrap_or(2));
        }
        let index = cx.setup()?.paths.open()?;
        match self {
            Self::Decompile { .. } | Self::Lua { .. } | Self::Saves(_) => unreachable!(),
            Self::Image { key, mip, out } => {
                cx.check_output(&out)?;
                let png = plumb_server::image::png(&index, &key, None, mip)?;
                std::fs::write(&out, &png).with_context(|| format!("writing {}", out.display()))?;
                println!("{key} mip {mip}: {} bytes to {}", png.len(), out.display());
                Ok(())
            }
            Self::Read { key, syntax: None, .. } => out.print(&workspace::read(&index, &key)?, text::resource_text),
            Self::Read {
                key,
                syntax: Some(syntax),
                owner,
                ..
            } => out.print(
                &source::source(
                    &index,
                    &index.groups()?,
                    source::Sources {
                        annotations: &cx.annotations()?,
                        library: &cx.library()?,
                        cache: &source::SourceCache::default(),
                        generation: 0,
                        results: None,
                    },
                    source::SourceRequest {
                        owner: owner.as_deref(),
                        ..source::SourceRequest::new(&key, syntax.parse()?)
                    },
                )?,
                text::source,
            ),
            Self::References { key, limit } => out.print(
                &workspace::references(&index, &index.groups()?, &key, limit)?,
                text::references,
            ),
            Self::Overrides { key, fields } => out.print(&workspace::overrides(&index, &key, fields)?, text::overrides),
            Self::History { key, fields } => out.print(&workspace::pack_history(&index, &key, fields)?, text::history),
            Self::Search {
                text,
                limit,
                kind: None,
                ..
            } => out.print(
                &workspace::search(&index, &index.groups()?, &text, limit, DEFAULT_LANGUAGE)?,
                |hits| text::search(hits),
            ),
            Self::Search {
                text,
                limit,
                kind: Some(kind),
                offset,
            } => out.print(
                &workspace::search_kind(&index, &index.groups()?, &text, kind, offset, limit, DEFAULT_LANGUAGE)?,
                text::search_page,
            ),
            Self::Libraries => {
                let catalog = Catalog::read(&index)?;
                out.print(
                    &catalog::libraries(&catalog, &workspace::tree_counts(&index)?),
                    |libraries| text::libraries(libraries),
                )
            }
            Self::Resolve { uri, limit } => out.print(
                &entity::resolve(&index, &index.groups()?, &uri, limit, DEFAULT_LANGUAGE)?,
                entity::Resolved::text,
            ),
            Self::Callers { key, depth } => {
                out.print(&calls(&index, &key, Direction::Callers, depth)?, text::call_tree)
            }
            Self::Callees { key, depth } => {
                out.print(&calls(&index, &key, Direction::Callees, depth)?, text::call_tree)
            }
            Self::Annotate { address, field, value } => {
                let done = plumb_server::annotations::annotate(
                    &index,
                    &index.groups()?,
                    plumb_server::annotations::Stores {
                        annotations: &cx.annotations()?,
                        library: &cx.library()?,
                        generation: 0,
                    },
                    &address,
                    &field,
                    value.as_deref(),
                )?;
                out.print(&done, |done| format!("{} annotated in {}\n", done.tree, done.path))
            }
            Self::Catalog => out.print(&catalog::categories(&Catalog::read(&index)?), |roots| {
                text::catalog(roots)
            }),
            Self::GameMods => out.print(&plumb_server::game_mods::game_mods(&index.packages()?), text::game_mods),
            Self::Objects {
                category,
                sort,
                desc,
                offset,
                limit,
                library,
            } => {
                let filter = catalog::Filter {
                    category: &category,
                    library: library.as_deref().map(catalog::parse_library).transpose()?,
                };
                let page = catalog::objects_in(
                    &Catalog::read(&index)?,
                    filter,
                    sort,
                    desc,
                    offset,
                    limit,
                    DEFAULT_LANGUAGE,
                );
                out.print(&page, |page| text::objects(&category, page))
            }
        }
    }
}

fn calls(index: &plumb_db::Index, key: &str, direction: Direction, depth: u32) -> Result<plumb_api::CallTree> {
    let limits = CallLimits {
        depth,
        ..CallLimits::default()
    };
    entity::calls(index, &index.groups()?, key, direction, limits, DEFAULT_LANGUAGE, None)
}

/// The package's first entry for `query`, a local group matching either stored form,
/// `0xFFFFFFFF` or `0xFFFFFFFE`.
fn package_entry<'a>(package: &'a Package, query: &KeyQuery) -> Option<&'a plumb_core::dbpf::Entry> {
    package.entries.iter().find(|e| {
        let group = match query.group {
            GroupQuery::Group(g) => e.key.group == g,
            GroupQuery::Local(_) => plumb_db::is_local(e.key.group),
        };
        group
            && e.key.type_id == query.type_id
            && e.key.instance == query.instance
            && query.resource.is_none_or(|r| r == e.key.resource)
    })
}

/// The text form of `key` in the package at `path`, as `plumb unpack` writes it, in the layout
/// `resource read` prints from the indexes.
fn read_package(path: &Path, key: &str) -> Result<()> {
    let query: KeyQuery = key.parse()?;
    let package = Package::open(path)?;
    let entry = package_entry(&package, &query).with_context(|| format!("{query} is not in {}", path.display()))?;
    let group = entry.key.group;
    let symbols = PackageSymbols::new(&package);
    let layout = Layout::new(&package, &symbols, Some(&[group]));
    let file = layout
        .resource_file(&package, &symbols, entry.key)
        .with_context(|| format!("{query} can't be read"))?;
    let mut out = format!("{query} ({})\n{}\n\n", path.display(), file.path);
    match &file.form {
        Form::Raw(note) => {
            out.push_str(&format!("raw, {} bytes\n", file.data.len()));
            if let Some(note) = note {
                out.push_str(&format!("{note}\n"));
            }
        }
        _ => out.push_str(&String::from_utf8_lossy(&file.data)),
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    print!("{out}");
    Ok(())
}

/// Decompiles the BHAV `key`, from the indexes or from the package at `package`.
fn decompile(cx: &Context, key: &str, package: Option<&Path>, level: u8) -> Result<()> {
    let query: KeyQuery = key.parse()?;
    let print = |resources: &dyn plumb_source::Resources, group: u32| -> Result<()> {
        let key = plumb_core::ResourceKey {
            type_id: query.type_id,
            group,
            instance: query.instance,
            resource: query.resource.unwrap_or(0),
        };
        let data = resources.get(&key).with_context(|| format!("{query} is not loaded"))?;
        let bhav = plumb_resources::Bhav::parse(&data).with_context(|| format!("{query} isn't a readable BHAV"))?;
        let symbols = PackageSymbols::new(resources);
        let printed = super::sima::decompile_level(resources, &symbols, key, &bhav, level);
        print!("{}", printed.text);
        Ok(())
    };
    if let Some(path) = package {
        let package = Package::open(path)?;
        let group = package_entry(&package, &query).map_or(LOCAL_GROUP, |e| e.key.group);
        return print(&package, group);
    }
    let index = cx.setup()?.paths.open()?;
    let scope = query.scope();
    let groups = index.groups()?;
    let mut scopes = vec![scope];
    scopes.extend(groups.semiglobal_of(scope));
    scopes.push(i64::from(plumb_db::GLOBAL_GROUP));
    scopes.dedup();
    let view = index.group_view(&scopes)?;
    print(&view, u32::try_from(scope).unwrap_or(u32::MAX))
}

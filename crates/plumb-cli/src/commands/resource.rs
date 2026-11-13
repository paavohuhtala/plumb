//! `plumb resource`: one resource in the effective view of the game and installed mods, read from
//! the indexes. Each command parses into the `plumb-api` request type of the MCP tool of the same
//! name, so its arguments and defaults are the tool's, and prints what the tool answers, from the
//! same renderer, or with `--json` the `plumb-api` type the daemon's route returns.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};
use clap::{Args, Subcommand};
use plumb_api as api;
use plumb_core::Package;
use plumb_db::{GroupQuery, KeyQuery};
use plumb_server::catalog::{self, Catalog};
use plumb_server::cloning::{self, Env};
use plumb_server::entity::{self, CallLimits, Direction};
use plumb_server::{language, source, text, workspace};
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
        #[command(flatten)]
        args: api::ReadRequest,
        /// Read the resource from this package file instead, with names from the package alone.
        #[arg(long)]
        package: Option<PathBuf>,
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
    References(api::ReferencesRequest),
    /// The live copies of a resource in the game and user content, the winning one first.
    Overrides(api::OverridesRequest),
    /// A resource's versions across the packs' copies of the folders the game reads from the
    /// newest pack only.
    History(api::HistoryRequest),
    /// A summary of an object, a tree, a library or any other resource.
    Resolve(api::ResolveRequest),
    /// The trees calling a tree, and theirs, with the interactions and hooks running each; for a
    /// Lua script, the scripts reading what it defines and the trees running it.
    Callers(api::CallsRequest),
    /// The trees a tree calls, and theirs; for a Lua script, the scripts it uses and the engine
    /// functions it calls.
    Callees(api::CallsRequest),
    /// The Buy and Build mode categories with their object counts and paths.
    Catalog,
    /// The loaded objects in a catalog category and its subcategories.
    Objects(api::ObjectsRequest),
    /// The floor and wall patterns Build mode offers, with their materials and textures.
    Patterns(api::PatternsRequest),
    /// The semi-global libraries, the global group first, with their tree and object counts.
    Libraries,
    /// The mods installed in the game folder: the game packages that aren't Maxis's, by mod
    /// where it is known, with the signals behind each verdict.
    #[command(alias = "game_mods")]
    GameMods,
    /// An object's static 3D model: the shapes, subsets, materials and textures of the glTF the
    /// daemon serves at /api/model.
    Model {
        #[command(flatten)]
        args: api::ModelRequest,
        /// Also write the binary glTF here.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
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
    Lua(api::LuaRequest),
    /// Annotate decompiled code: a comment on a node, or a name or type for a variable.
    Annotate(api::Annotate),
    /// Find loaded resources by key, GUID, name or string text.
    Search(api::SearchRequest),
    /// What a source tree's group folder that inherits (a clone, or an override of a game group)
    /// inherits, forks and adds.
    Lineage(api::LineageRequest),
    /// The neighbourhoods: `hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`,
    /// `lot`, `save-check`, `save-copies`, `save-diff`.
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
            args,
            package: Some(package),
        } = &self
        {
            if out.json {
                bail!("--json reads from the indexes; with --package, read prints text only");
            }
            let lua = match args.syntax {
                Some(api::Syntax::Disasm) => plumb_server::lua::LuaView::Listing,
                _ => plumb_server::lua::LuaView::Source,
            };
            return read_package(package, &args.key, lua);
        }
        if let Self::Lua(a) = &self {
            let limit = a.limit.as_usize();
            return out.print(&plumb_server::lua::search_api(&a.query, limit), |_| {
                plumb_server::lua::search(&a.query, limit)
            });
        }
        if let Self::Decompile { key, package, level } = &self {
            return decompile(cx, key, package.as_deref(), level.unwrap_or(2));
        }
        if let Self::Lineage(a) = &self {
            let env = Env::new(cx.setup()?, |path| cx.check_output(path));
            return out.print(&cloning::lineage(&env, a)?, cloning::text::lineage);
        }
        let index = cx.setup()?.paths.open()?;
        match self {
            Self::Decompile { .. } | Self::Lua(_) | Self::Lineage(_) | Self::Saves(_) => unreachable!(),
            Self::Image { key, mip, out } => {
                cx.check_output(&out)?;
                let png = plumb_server::image::png(&index, &key, None, mip)?;
                std::fs::write(&out, &png).with_context(|| format!("writing {}", out.display()))?;
                println!("{key} mip {mip}: {} bytes to {}", png.len(), out.display());
                Ok(())
            }
            Self::Read { args, .. } => match args.syntax {
                None => out.print(
                    &workspace::read_copy(&index, &index.groups()?, &args.key, args.copy.as_deref())?,
                    text::resource_text,
                ),
                Some(api::Syntax::Disasm) => out.print(
                    &workspace::read_copy_view(
                        &index,
                        &index.groups()?,
                        &args.key,
                        args.copy.as_deref(),
                        plumb_server::lua::LuaView::Listing,
                    )?,
                    text::resource_text,
                ),
                Some(syntax) => out.print(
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
                            key: &args.key,
                            syntax,
                            owner: args.owner.as_deref(),
                            copy: args.copy.as_deref(),
                        },
                    )?,
                    text::source,
                ),
            },
            Self::References(a) => out.print(
                &workspace::references(&index, &index.groups()?, &a.key, a.limit.as_usize())?,
                text::references,
            ),
            Self::Overrides(a) => out.print(&workspace::overrides(&index, &a.key, a.fields)?, text::overrides),
            Self::History(a) => out.print(&workspace::pack_history(&index, &a.key, a.fields)?, text::history),
            Self::Search(a) => {
                a.check()?;
                let lang = language::parse(a.lang.as_deref())?;
                let (groups, limit) = (index.groups()?, a.limit.as_usize());
                match a.kind {
                    None => out.print(&workspace::search(&index, &groups, &a.text, limit, lang)?, |hits| {
                        text::search(hits)
                    }),
                    Some(kind) => {
                        let offset = a.offset.as_usize();
                        let page = workspace::search_kind(&index, &groups, &a.text, kind, offset, limit, lang)?;
                        out.print(&page, text::search_page)
                    }
                }
            }
            Self::Model { args, out: glb } => {
                if let Some(path) = &glb {
                    cx.check_output(path)?;
                }
                let mmats = plumb_server::cache::Cached::default();
                let built = plumb_server::model::build(&index, &mmats.at(0), &plumb_server::model::Request::of(&args))
                    .map_err(plumb_server::model::Problem::into_error)?;
                if let Some(path) = glb {
                    std::fs::write(&path, &built.glb).with_context(|| format!("writing {}", path.display()))?;
                    eprintln!("{} bytes of glTF to {}", built.glb.len(), path.display());
                }
                out.print(&built.info, text::model)
            }
            Self::Libraries => {
                let catalog = Catalog::read(&index)?;
                out.print(
                    &catalog::libraries(&catalog, &workspace::tree_counts(&index)?),
                    |libraries| text::libraries(libraries),
                )
            }
            Self::Resolve(a) => {
                let lang = language::parse(a.lang.as_deref())?;
                let owner = a.owner_group()?;
                out.print(
                    &entity::resolve(&index, &index.groups()?, &a.key, a.limit.as_usize(), lang, owner)?,
                    entity::Resolved::text,
                )
            }
            Self::Callers(a) => out.print(&calls(&index, &a, Direction::Callers)?, text::call_tree),
            Self::Callees(a) => out.print(&calls(&index, &a, Direction::Callees)?, text::call_tree),
            Self::Annotate(a) => {
                let done = plumb_server::annotations::annotate(
                    &index,
                    &index.groups()?,
                    plumb_server::annotations::Stores {
                        annotations: &cx.annotations()?,
                        library: &cx.library()?,
                        generation: 0,
                    },
                    &a.address,
                    &a.field,
                    a.value.as_deref(),
                )?;
                out.print(&done, |done| format!("{} annotated in {}\n", done.tree, done.path))
            }
            Self::Catalog => out.print(&catalog::categories(&Catalog::read(&index)?), |roots| {
                text::catalog(roots)
            }),
            Self::GameMods => out.print(&plumb_server::game_mods::game_mods(&index.packages()?), text::game_mods),
            Self::Patterns(a) => {
                let all = plumb_server::patterns::read(&index, &cx.setup()?.game_dir)?;
                out.print(
                    &plumb_server::patterns::list(&all.items, &a),
                    plumb_server::patterns::text,
                )
            }
            Self::Objects(a) => {
                let lang = language::parse(a.lang.as_deref())?;
                let filter = catalog::Filter {
                    category: &a.category,
                    library: a.library.as_deref().map(catalog::parse_library).transpose()?,
                };
                let offset = usize::try_from(a.offset).unwrap_or(usize::MAX);
                let catalog = Catalog::read(&index)?;
                let page = catalog::objects_in(&catalog, filter, a.sort, a.desc, offset, a.limit.as_usize(), lang);
                out.print(&page, |page| text::objects(&a.category, page))
            }
        }
    }

    /// The arguments of the MCP tool this command is, as JSON with every default filled in;
    /// `None` for a command that is no tool.
    #[cfg(test)]
    pub fn arguments(&self) -> Option<serde_json::Value> {
        fn json<T: serde::Serialize>(args: &T) -> Option<serde_json::Value> {
            serde_json::to_value(args).ok()
        }
        match self {
            Self::Read { args, .. } => json(args),
            Self::Model { args, .. } => json(args),
            Self::References(a) => json(a),
            Self::Overrides(a) => json(a),
            Self::History(a) => json(a),
            Self::Resolve(a) => json(a),
            Self::Callers(a) | Self::Callees(a) => json(a),
            Self::Objects(a) => json(a),
            Self::Patterns(a) => json(a),
            Self::Lua(a) => json(a),
            Self::Annotate(a) => json(a),
            Self::Search(a) => json(a),
            Self::Lineage(a) => json(a),
            Self::Catalog | Self::Libraries | Self::GameMods => Some(serde_json::json!({})),
            Self::Saves(c) => c.arguments(),
            Self::Decompile { .. } | Self::Image { .. } => None,
        }
    }
}

fn calls(index: &plumb_db::Index, a: &api::CallsRequest, direction: Direction) -> Result<api::CallTree> {
    let lang = language::parse(a.lang.as_deref())?;
    let owner = a.owner_group()?;
    let limits = CallLimits {
        depth: a.depth.get(),
        ..CallLimits::default()
    };
    entity::calls(index, &index.groups()?, &a.key, direction, limits, lang, owner)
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
fn read_package(path: &Path, key: &str, lua: plumb_server::lua::LuaView) -> Result<()> {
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
        Form::Raw(note) => match plumb_server::lua::view(entry.key.type_id, &file.data, lua) {
            Some(Ok(script)) => out.push_str(&format!("{}\n\n{}", script.note, script.text)),
            other => {
                out.push_str(&format!("raw, {} bytes\n", file.data.len()));
                match (other, note) {
                    (Some(Err(e)), _) => out.push_str(&format!("The Lua chunk can't be read: {e}\n")),
                    (_, Some(note)) => out.push_str(&format!("{note}\n")),
                    _ => {}
                }
            }
        },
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

#[cfg(test)]
mod tests {
    use clap::Parser;
    use plumb_server::{ToolHttp, http_arguments, input_schema_of, mcp_arguments, mcp_tool_names};
    use serde_json::{Map, Value, json};

    use super::Command;

    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        command: Command,
    }

    /// The required arguments of each tool, in the order its command takes them.
    const REQUIRED: &[(&str, &[(&str, &str)])] = &[
        ("overrides", &[("key", "BHAV/7FD46CD0/2042")]),
        ("references", &[("key", "BHAV/7FD46CD0/2042")]),
        ("search", &[("text", "lot")]),
        ("read", &[("key", "BHAV/7FD46CD0/2042")]),
        ("resolve", &[("key", "plumb:object/0x12345678")]),
        ("callers", &[("key", "plumb:tree/7FD46CD0/105")]),
        ("callees", &[("key", "plumb:tree/7FD46CD0/105")]),
        ("catalog", &[]),
        ("objects", &[]),
        ("patterns", &[]),
        ("game_errors", &[]),
        ("libraries", &[]),
        ("lua", &[("query", "Lot")]),
        (
            "annotate",
            &[("address", "plumb:tree/7FD46CD0/105"), ("field", "comment")],
        ),
        ("game_mods", &[]),
        ("history", &[("key", "OBJD/7F03B3AF/41A7")]),
        ("model", &[("key", "OBJD/7F7EDDE7/41DA")]),
        ("hoods", &[]),
        ("hood", &[("uri", "N001")]),
        ("sims", &[("uri", "N001")]),
        ("sim", &[("uri", "N001/0x12")]),
        ("relationships", &[("uri", "N001/0x12")]),
        ("memories", &[("uri", "N001/0x12")]),
        ("lots", &[("uri", "N001")]),
        ("lot", &[("uri", "N001/11")]),
        ("save_check", &[("uri", "N001")]),
        ("save_copies", &[]),
        ("save_diff", &[("copy", "2026-11-06-1915")]),
        ("lineage", &[("folder", "objects/retro-tv")]),
        ("clone", &[("base", "tv"), ("out", "retro"), ("name", "Retro TV")]),
        ("fork", &[("folder", "retro")]),
        ("revert", &[("paths", "retro/objects/retro-tv/ttab/0081.toml")]),
    ];

    /// The tools with a `plumb resource` command: all but those that change a working copy,
    /// which are `plumb save` commands, and those that write source trees, which are the
    /// `plumb clone`, `fork` and `revert` commands. Their arguments are still read alike over MCP.
    fn resource_tools() -> Vec<String> {
        let write = plumb_server::saves::WRITE_TOOLS;
        mcp_tool_names()
            .into_iter()
            .filter(|t| !write.iter().any(|(w, _)| w == t))
            .collect()
    }

    fn required(tool: &str) -> &'static [(&'static str, &'static str)] {
        let sample = REQUIRED.iter().find(|(t, _)| *t == tool);
        sample.unwrap_or_else(|| panic!("no sample arguments for {tool}")).1
    }

    /// `required` and `extra` as MCP arguments, an HTTP query string and command-line arguments.
    fn given(required: &[(&str, &str)], extra: &[(&str, u64)]) -> (Value, String, Vec<String>) {
        // `paths` is the one list among the required arguments.
        let value = |name: &str, v: &str| if name == "paths" { json!([v]) } else { json!(v) };
        let mut json: Map<String, Value> = required.iter().map(|&(n, v)| (n.into(), value(n, v))).collect();
        let mut query: Vec<String> = required.iter().map(|(n, v)| format!("{n}={v}")).collect();
        let mut argv: Vec<String> = required.iter().map(|(_, v)| v.to_string()).collect();
        for &(name, value) in extra {
            json.insert(name.into(), json!(value));
            query.push(format!("{name}={value}"));
            argv.extend([format!("--{name}"), value.to_string()]);
        }
        (Value::Object(json), query.join("&"), argv)
    }

    /// What `plumb resource <tool> <argv>` reads, as the tool's arguments; for a tool of the
    /// running game, `plumb game <verb> <argv>`.
    fn command_arguments(tool: &str, argv: &[String]) -> Result<Value, String> {
        if let Some((_, verb)) = plumb_server::game::GAME_TOOLS.iter().find(|(t, _)| *t == tool) {
            #[derive(Parser)]
            struct GameCli {
                #[command(subcommand)]
                command: crate::commands::game::Command,
            }
            let argv = ["game", verb].into_iter().map(String::from).chain(argv.iter().cloned());
            let parsed = GameCli::try_parse_from(argv).map_err(|e| e.to_string())?;
            return Ok(parsed
                .command
                .arguments()
                .unwrap_or_else(|| panic!("`plumb game {verb}` is no tool")));
        }
        let argv = ["resource", tool]
            .into_iter()
            .map(String::from)
            .chain(argv.iter().cloned());
        let parsed = Cli::try_parse_from(argv).map_err(|e| e.to_string())?;
        Ok(parsed
            .command
            .arguments()
            .unwrap_or_else(|| panic!("`plumb resource {tool}` is no tool")))
    }

    /// For every MCP tool, the MCP server, the tool's HTTP route and its `plumb resource` command
    /// read the same arguments from the required ones alone, with the defaults its input schema
    /// states.
    #[test]
    fn every_tool_reads_its_defaults_alike() {
        for tool in resource_tools() {
            let required = required(&tool);
            let schema = input_schema_of(&tool).unwrap();
            let names = schema["required"].as_array().into_iter().flatten();
            let mut names: Vec<&str> = names.filter_map(Value::as_str).collect();
            let mut sample: Vec<&str> = required.iter().map(|(n, _)| *n).collect();
            names.sort_unstable();
            sample.sort_unstable();
            assert_eq!(names, sample, "{tool}'s required arguments");

            let (json, query, argv) = given(required, &[]);
            let mcp = mcp_arguments(&tool, json).unwrap().unwrap();
            for (name, property) in schema["properties"].as_object().unwrap() {
                let expected = match property.get("default") {
                    Some(default) => default.clone(),
                    None if sample.contains(&name.as_str()) => mcp[name].clone(),
                    None => Value::Null,
                };
                assert_eq!(mcp[name], expected, "{tool}: {name} is what its schema says");
            }
            let (http, from_query) = http_arguments(&tool, &query).unwrap();
            if http == ToolHttp::Query {
                assert_eq!(from_query.unwrap(), mcp, "{tool} over HTTP");
            }
            if !plumb_server::cloning::WRITE_TOOLS.contains(&tool.as_str()) {
                assert_eq!(command_arguments(&tool, &argv).unwrap(), mcp, "plumb resource {tool}");
            }
        }
    }

    /// Every count takes the ends of its range and refuses a value past them, over MCP, HTTP and
    /// the command line alike, and its description states its default and maximum.
    #[test]
    fn every_tool_refuses_counts_out_of_range() {
        for tool in resource_tools() {
            let required = required(&tool);
            let schema = input_schema_of(&tool).unwrap();
            for (name, property) in schema["properties"].as_object().unwrap() {
                let (Some(min), Some(max)) = (property["minimum"].as_u64(), property["maximum"].as_u64()) else {
                    continue;
                };
                let description = property["description"].as_str().unwrap_or_default();
                let default = &property["default"];
                assert!(
                    description.contains(&format!("default {default}")) && description.contains(&max.to_string()),
                    "{tool}: the description of {name} states its default and maximum: {description}"
                );
                let mut cases = vec![(min, true), (max, true), (max + 1, false)];
                if min > 0 {
                    cases.push((min - 1, false));
                }
                for (value, fits) in cases {
                    let (json, query, argv) = given(required, &[(name, value)]);
                    let mcp = mcp_arguments(&tool, json).unwrap().map_err(|e| e.to_string());
                    assert_eq!(mcp.is_ok(), fits, "{tool} over MCP with {name} {value}: {mcp:?}");
                    let (http, from_query) = http_arguments(&tool, &query).unwrap();
                    if http == ToolHttp::Query {
                        let from_query = from_query.map_err(|e| e.to_string());
                        assert_eq!(from_query.is_ok(), fits, "{tool} over HTTP with {name} {value}");
                        if fits {
                            assert_eq!(from_query, mcp);
                        }
                    }
                    let command = command_arguments(&tool, &argv);
                    assert_eq!(command.is_ok(), fits, "plumb resource {tool} --{name} {value}");
                    if fits {
                        assert_eq!(command, mcp);
                    }
                }
            }
        }
    }
}

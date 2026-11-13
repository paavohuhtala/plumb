//! The MCP server at `/mcp`: JSON-RPC over HTTP POST, each request answered with one JSON
//! response. Every tool returns the same text as its `plumb resource` subcommand. A tool's
//! arguments are a `plumb-api` request type: its input schema is derived from that type and its
//! arguments deserialize into it, as its HTTP route and `plumb resource` command parse it.
//! `initialize` starts a session ([`crate::agents`]), whose tool calls the web UI sees.

use std::sync::Arc;

use plumb_api as api;
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::catalog;
use crate::entity::{self, CallLimits, Direction};
use crate::workspace::{self, Workspace};
use crate::{source, text};

/// Protocol versions this server speaks, newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Plumb reads The Sims 2's game data and installed mods. Resources are \
addressed by key URIs, plumb:TYPE/GROUP/INSTANCE in hex (plumb:BHAV/7FD46CD0/2042), with \
local:<file stem> as the group of a package's local resources. A Lua script (OLUA or GLUA) is plumb:lua/<script name> (plumb:lua/Shop2Tuning), the name the game's Lua state knows it by.";

/// How a tool's HTTP route takes its arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Http {
    /// A GET route reading the query string.
    Query,
    /// A POST route reading a JSON body, as the MCP tool reads its arguments.
    Json,
    /// No route.
    None,
}

type Run = Box<dyn Fn(&Workspace, Value) -> anyhow::Result<String> + Send + Sync>;

/// A tool: its name, its arguments' `plumb-api` request type, and what it answers.
pub(crate) struct Tool {
    name: &'static str,
    description: &'static str,
    http: Http,
    schema: fn() -> Value,
    /// The arguments read as the tool reads them, serialized back with every default filled in.
    normalized: fn(Value) -> anyhow::Result<Value>,
    /// The same from a query string, read as the tool's GET route reads it.
    query_normalized: fn(&str) -> anyhow::Result<Value>,
    run: Run,
}

/// Tool `name`, taking arguments of type `T`.
pub(crate) fn tool<T>(
    name: &'static str,
    http: Http,
    description: &'static str,
    run: fn(&Workspace, T) -> anyhow::Result<String>,
) -> Tool
where
    T: DeserializeOwned + Serialize + JsonSchema + 'static,
{
    Tool {
        name,
        description,
        http,
        schema: input_schema::<T>,
        normalized: |args| Ok(serde_json::to_value(arguments::<T>(args)?)?),
        query_normalized: |query| {
            let args: T = crate::http::query_args(query).map_err(|e| anyhow::anyhow!(api::BadArgument(e)))?;
            Ok(serde_json::to_value(args)?)
        },
        run: Box::new(move |ws, args| run(ws, arguments(args)?)),
    }
}

/// A tool's arguments, refused with the argument at fault when they don't fit `T`.
fn arguments<T: DeserializeOwned>(args: Value) -> anyhow::Result<T> {
    let args = if args.is_null() { json!({}) } else { args };
    serde_path_to_error::deserialize(args).map_err(|e| anyhow::anyhow!(api::BadArgument(e.to_string())))
}

/// The input schema of a tool taking `T`: subschemas inline, optional arguments as their type
/// alone rather than also null, and no title or description, which the tool has. Each argument's
/// description, default and range come from its field.
fn input_schema<T: JsonSchema>() -> Value {
    let settings = SchemaSettings::draft2020_12().with(|s| {
        s.inline_subschemas = true;
        s.meta_schema = None;
    });
    let mut schema = settings.into_generator().into_root_schema_for::<T>().to_value();
    if let Some(schema) = schema.as_object_mut() {
        schema.remove("title");
        schema.remove("description");
        schema.entry("properties").or_insert_with(|| json!({}));
    }
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        properties.values_mut().for_each(not_null);
    }
    schema
}

/// `schema` without null among its values, and its description on one line as doc comments wrap.
fn not_null(schema: &mut Value) {
    let Some(object) = schema.as_object_mut() else {
        return;
    };
    if let Some(Value::String(description)) = object.get_mut("description") {
        *description = description.replace('\n', " ");
    }
    if let Some(Value::Array(types)) = object.get_mut("type") {
        types.retain(|t| t != "null");
        if let [only] = types.as_slice() {
            let only = only.clone();
            object.insert("type".into(), only);
        }
    }
    if let Some(Value::Array(values)) = object.get_mut("enum") {
        values.retain(|v| !v.is_null());
    }
    for key in ["anyOf", "oneOf"] {
        let Some(Value::Array(alternatives)) = object.get_mut(key) else {
            continue;
        };
        alternatives
            .retain(|a| a.get("type").and_then(Value::as_str) != Some("null") && a.get("const") != Some(&Value::Null));
        if let [only] = alternatives.as_slice() {
            let only = only.as_object().cloned().unwrap_or_default();
            object.remove(key);
            for (k, v) in only {
                object.entry(k).or_insert(v);
            }
        }
    }
}

/// The arguments of `catalog`, `libraries` and `game_mods`.
#[derive(Default, Serialize, Deserialize, JsonSchema)]
struct NoArguments {}

/// The language a `lang` argument names.
fn language(code: Option<&str>) -> anyhow::Result<u8> {
    crate::language::parse(code).map_err(|e| anyhow::anyhow!(api::BadArgument(e.to_string())))
}

fn tools() -> Vec<Tool> {
    let mut tools = vec![
        tool(
            "overrides",
            Http::Query,
            "The copies of a resource the game loads, from the game and installed mods, the winning one first. Same as `plumb resource overrides`.",
            |ws, a: api::OverridesRequest| {
                ws.with_index(|index| Ok(text::overrides(&workspace::overrides(index, &a.key, a.fields)?)))
            },
        ),
        tool(
            "references",
            Http::Query,
            "What a resource refers to (trees it calls, constants and strings it reads, objects it names) and the loaded resources referring to it (callers, interactions and hooks running a tree, readers of a table, trees naming an object's GUID, for a Lua script the scripts using it and the trees running it). Same as `plumb resource references`.",
            |ws, a: api::ReferencesRequest| {
                ws.with_groups(|index, groups| {
                    let refs = workspace::references(index, groups, &a.key, a.limit.as_usize())?;
                    Ok(text::references(&refs))
                })
            },
        ),
        tool(
            "search",
            Http::Query,
            "Find loaded resources by key URI, object GUID, name (trees, objects, constant tables, semi-global libraries; substring) or string text (words, the last one as a prefix). Same as `plumb resource search`.",
            search,
        ),
        tool(
            "read",
            Http::Query,
            "The text form of a loaded resource, as plumb unpack writes it: BHAVs as SimAntics assembly (.sasm) with names from context, other coding resources as TOML. For a tree, syntax sima decompiles it. A Lua script (OLUA, GLUA, plumb:lua/<name>) reads as decompiled Lua 5.0 source, or with syntax disasm as its instruction listing. Same as `plumb resource read`.",
            read,
        ),
        tool(
            "resolve",
            Http::Query,
            "A summary of what a URI names. A library (plumb:library/<group>): its trees, tables and the objects using it. An object (plumb:object/<GUID> or an OBJD key): catalog name, price, library, interactions with their trees, event hooks, trees, constant and string tables. A tree (plumb:tree/<group>/<instance> or a BHAV key): scope, owners, parameter names, what runs and calls it, what it calls. Any other key: where it comes from and its reference counts. Same as `plumb resource resolve`.",
            |ws, a: api::ResolveRequest| {
                let lang = language(a.lang.as_deref())?;
                let owner = a.owner_group()?;
                ws.with_groups(|index, groups| {
                    Ok(entity::resolve(index, groups, &a.key, a.limit.as_usize(), lang, owner)?.text())
                })
            },
        ),
        tool(
            "callers",
            Http::Query,
            "The trees calling a tree, and theirs, to a depth, with the interactions and event hooks running each as leaves. For a Lua script (plumb:lua/<name>), the scripts reading what it defines, then the trees running it. Same as `plumb resource callers`.",
            |ws, a| calls(ws, a, Direction::Callers),
        ),
        tool(
            "callees",
            Http::Query,
            "The trees a tree calls, and theirs, to a depth; calls that depend on the running object are marked. A tree lists the Lua scripts it runs, and a script (plumb:lua/<name>) the scripts it uses and the engine functions it calls. Same as `plumb resource callees`.",
            |ws, a| calls(ws, a, Direction::Callees),
        ),
        tool(
            "catalog",
            Http::Query,
            "The Buy and Build mode categories with the number of loaded objects in each, and their paths for the objects tool; objects outside the catalog are under none. Multi-tile objects count once. Same as `plumb resource catalog`.",
            |ws, NoArguments {}| ws.catalog().map(|c| text::catalog(&catalog::categories(&c))),
        ),
        tool(
            "objects",
            Http::Query,
            "The loaded objects in a catalog category and its subcategories, by OBJD key with catalog name, price, the first pack that has it, library and nonzero needs ratings. Same as `plumb resource objects`.",
            objects,
        ),
        tool(
            "libraries",
            Http::Query,
            "The semi-global libraries, the global group first, with their number of trees and of objects using them, and their plumb:library URIs for resolve and the objects tool. Same as `plumb resource libraries`.",
            |ws, NoArguments {}| ws.libraries().map(|l| text::libraries(&l)),
        ),
        tool(
            "lua",
            Http::None,
            "The game's Lua engine API: functions whose name, namespace or class contains the query, with signature, effect (pure, frame_read, frame_write, error, runs_tree, world_read, world_write, ui), the Lua states that have it, and the errors it raises. Scripts run synchronously in primitive 0x7E and nothing yields. Same as `plumb resource lua`.",
            |_, a: api::LuaRequest| Ok(crate::lua::search(&a.query, a.limit.as_usize())),
        ),
        tool(
            "annotate",
            Http::Json,
            "Annotates decompiled code: a comment on a node (#n15), or a name or type for a variable (#local[0]@n4), written to the tree's annotation file; or the tree's function name (#fn, field name), a parameter's name or type (#param[0]) or a result's type (#result[0]), written to its library declaration. Comments print above their nodes in Sima. An empty value removes the annotation. Same as `plumb resource annotate`.",
            |ws, a: api::Annotate| {
                ws.with_groups(|index, groups| {
                    let value = a.value.as_deref();
                    let done = crate::annotations::annotate(index, groups, ws.stores(), &a.address, &a.field, value)?;
                    let _ = ws.events.send(api::Event::Annotated {
                        tree: done.tree.clone(),
                    });
                    Ok(format!("{} annotated in {}\n", done.tree, done.path))
                })
            },
        ),
        tool(
            "model",
            Http::Query,
            "An object's static 3D model as the daemon's /api/model route serves it in binary glTF: the shapes, mesh groups (subsets) with vertex and triangle counts, and each group's material, shader family and textures, by OBJD key, model name index, colour option family and level of detail. Same as `plumb resource model`.",
            |ws, a: api::ModelRequest| {
                ws.with_index(|index| {
                    let built = crate::model::cached(
                        index,
                        &ws.mmats.at(ws.generation()),
                        &ws.models.at(ws.generation()),
                        &crate::model::Request::of(&a),
                    )?;
                    Ok(text::model(&built.info))
                })
            },
        ),
        tool(
            "game_mods",
            Http::Query,
            "The mods installed in the game folder: every game package that isn't Maxis's, as known mods by name, replaced Maxis files, added packages, packages that are probably not Maxis's, and premade neighbourhoods, each with the signals behind the verdict and how sure it is. Same as `plumb resource game-mods`.",
            |ws, NoArguments {}| {
                ws.package_rows()
                    .map(|rows| text::game_mods(&crate::game_mods::game_mods(&rows)))
            },
        ),
        tool(
            "history",
            Http::Query,
            "A resource's versions across the expansion and stuff packs' copies of the files the game reads from the newest pack only (objects.package and others). Same as `plumb resource history`.",
            |ws, a: api::HistoryRequest| {
                ws.with_index(|index| Ok(text::history(&workspace::pack_history(index, &a.key, a.fields)?)))
            },
        ),
    ];
    tools.extend(crate::saves::mcp::tools());
    tools.extend(crate::cloning::mcp::tools());
    tools.extend(crate::patterns::tools());
    tools.extend(crate::game::tools());
    tools
}

fn search(ws: &Workspace, a: api::SearchRequest) -> anyhow::Result<String> {
    a.check()?;
    let lang = language(a.lang.as_deref())?;
    let limit = a.limit.as_usize();
    ws.with_groups(|index, groups| match a.kind {
        None => Ok(text::search(&workspace::search(index, groups, &a.text, limit, lang)?)),
        Some(kind) => {
            let offset = a.offset.as_usize();
            let page = workspace::search_kind(index, groups, &a.text, kind, offset, limit, lang)?;
            Ok(text::search_page(&page))
        }
    })
}

fn read(ws: &Workspace, a: api::ReadRequest) -> anyhow::Result<String> {
    let Some(syntax) = a.syntax else {
        return ws.with_groups(|index, groups| {
            let text = workspace::read_copy(index, groups, &a.key, a.copy.as_deref())?;
            Ok(text::resource_text(&text))
        });
    };
    if syntax == api::Syntax::Disasm {
        return ws.with_groups(|index, groups| {
            let text =
                workspace::read_copy_view(index, groups, &a.key, a.copy.as_deref(), crate::lua::LuaView::Listing)?;
            Ok(text::resource_text(&text))
        });
    }
    ws.with_groups(|index, groups| {
        let request = source::SourceRequest {
            key: &a.key,
            syntax,
            owner: a.owner.as_deref(),
            copy: a.copy.as_deref(),
        };
        Ok(text::source(&source::source(index, groups, ws.sources(), request)?))
    })
}

fn calls(ws: &Workspace, a: api::CallsRequest, direction: Direction) -> anyhow::Result<String> {
    let lang = language(a.lang.as_deref())?;
    let owner = a.owner_group()?;
    let limits = CallLimits {
        depth: a.depth.get(),
        ..CallLimits::default()
    };
    ws.with_groups(|index, groups| {
        let tree = entity::calls(index, groups, &a.key, direction, limits, lang, owner)?;
        Ok(text::call_tree(&tree))
    })
}

fn objects(ws: &Workspace, a: api::ObjectsRequest) -> anyhow::Result<String> {
    let lang = language(a.lang.as_deref())?;
    let library = a.library.as_deref().map(catalog::parse_library).transpose()?;
    let all = ws.catalog()?;
    let filter = catalog::Filter {
        category: &a.category,
        library,
    };
    let offset = usize::try_from(a.offset).unwrap_or(usize::MAX);
    let page = catalog::objects_in(&all, filter, a.sort, a.desc, offset, a.limit.as_usize(), lang);
    Ok(text::objects(&a.category, &page))
}

/// The names of the tools, each also a `plumb resource` subcommand.
pub fn tool_names() -> Vec<String> {
    tools().iter().map(|t| t.name.to_owned()).collect()
}

/// Tool `name`'s input schema.
pub fn input_schema_of(name: &str) -> Option<Value> {
    tools().iter().find(|t| t.name == name).map(|t| (t.schema)())
}

/// Tool `name`'s arguments `args` read as the tool reads them, serialized back with every default
/// filled in.
pub fn mcp_arguments(name: &str, args: Value) -> Option<anyhow::Result<Value>> {
    tools().iter().find(|t| t.name == name).map(|t| (t.normalized)(args))
}

/// Tool `name`'s arguments read from `query` as its GET route reads them, serialized back with
/// every default filled in, with how the route takes them. A POST route reads its JSON body as
/// [`mcp_arguments`] does.
pub fn http_arguments(name: &str, query: &str) -> Option<(Http, anyhow::Result<Value>)> {
    let tools = tools();
    let tool = tools.iter().find(|t| t.name == name)?;
    Some((tool.http, (tool.query_normalized)(query)))
}

fn tools_list() -> Value {
    let tools = tools();
    let list = tools.iter().map(|t| {
        json!({
            "name": t.name,
            "description": t.description,
            "inputSchema": (t.schema)(),
        })
    });
    Value::Array(list.collect())
}

/// The answer to one JSON-RPC message.
#[derive(Debug, Default)]
pub struct Answer {
    /// `None` for a notification or a response.
    pub body: Option<Value>,
    /// The session an `initialize` started.
    pub session: Option<String>,
}

/// The answer to one JSON-RPC message from session `session`, if it gave one.
pub fn handle(ws: &Arc<Workspace>, session: Option<&str>, message: &Value) -> Answer {
    let mut answer = Answer::default();
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        return answer;
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    if method != "initialize"
        && let Some(session) = session
    {
        ws.agents.seen(session);
    }
    let Some(id) = message.get("id").cloned() else {
        return answer;
    };
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS.iter().find(|v| Some(**v) == asked).unwrap_or(&VERSIONS[0]);
            let client = params.pointer("/clientInfo/name").and_then(Value::as_str);
            answer.session = Some(ws.agents.connect(client.unwrap_or("unknown")));
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": true}},
                "serverInfo": {"name": "plumb", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools_list()})),
        "tools/call" => {
            if let Some(session) = session {
                let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
                ws.agents.called(session, name, uri_of(params.get("arguments")));
            }
            Ok(call(ws, &params))
        }
        _ => Err((-32601, format!("no method {method}"))),
    };
    answer.body = Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    });
    answer
}

/// The resource a tool call names: its `key`, `uri` or `address` argument, a key as a key URI.
fn uri_of(args: Option<&Value>) -> Option<String> {
    let args = args?;
    let given = ["key", "uri", "address"]
        .iter()
        .find_map(|a| args.get(a).and_then(Value::as_str))?;
    Some(match given.parse::<plumb_db::KeyQuery>() {
        Ok(key) => key.to_string(),
        Err(_) => given.to_owned(),
    })
}

fn call(ws: &Workspace, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let answer = match tools().iter().find(|t| t.name == name) {
        Some(tool) => (tool.run)(ws, args),
        None => Err(anyhow::anyhow!("no tool {name}")),
    };
    match answer {
        Ok(text) => json!({"content": [{"type": "text", "text": text}], "isError": false}),
        Err(e) => json!({"content": [{"type": "text", "text": format!("{e:#}")}], "isError": true}),
    }
}

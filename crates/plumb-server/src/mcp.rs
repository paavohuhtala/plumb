//! The MCP server at `/mcp`: JSON-RPC over HTTP POST, each request answered with one JSON
//! response. Every tool returns the same text as its `plumb resource` subcommand. `initialize`
//! starts a session ([`crate::agents`]), whose tool calls the web UI sees.

use std::sync::Arc;

use serde_json::{Value, json};

use plumb_resources::str::DEFAULT_LANGUAGE;

use crate::catalog;
use crate::entity::{self, CallLimits, Direction};
use crate::workspace::{self, Workspace};
use crate::{source, text};

/// Protocol versions this server speaks, newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Plumb reads The Sims 2's game data and installed mods. Resources are \
addressed by key URIs, plumb:TYPE/GROUP/INSTANCE in hex (plumb:BHAV/7FD46CD0/2042), with \
local:<file stem> as the group of a package's local resources.";

/// The names of the tools, each also a `plumb resource` subcommand.
pub fn tool_names() -> Vec<String> {
    let tools = tools();
    let names = tools.as_array().into_iter().flatten();
    names.filter_map(|t| t["name"].as_str().map(str::to_owned)).collect()
}

fn tools() -> Value {
    let key = json!({
        "type": "string",
        "description": "Key URI or TYPE/GROUP/INSTANCE[/RESOURCE] in hex, e.g. plumb:OBJD/7F03B3AF/41A7"
    });
    let tree = json!({
        "type": "string",
        "description": "A BHAV key or plumb:tree/<GROUP>/<INSTANCE>, e.g. plumb:BHAV/7FD46CD0/105"
    });
    let tools = json!([
        {
            "name": "overrides",
            "description": "The copies of a resource the game loads, from the game and installed mods, the winning one first. Same as `plumb resource overrides`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": key,
                    "fields": {"type": "boolean", "description": "Also the fields each copy changes in the one beneath it"}
                },
                "required": ["key"]
            }
        },
        {
            "name": "references",
            "description": "What a resource refers to (trees it calls, constants and strings it reads, objects it names) and the loaded resources referring to it (callers, interactions and hooks running a tree, readers of a table, trees naming an object's GUID). Same as `plumb resource references`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": key,
                    "limit": {"type": "integer", "description": "Most referrers to list (default 200)"}
                },
                "required": ["key"]
            }
        },
        {
            "name": "search",
            "description": "Find loaded resources by key URI, object GUID, name (trees, objects, constant tables, semi-global libraries; substring) or US English string text (words, the last one as a prefix). Same as `plumb resource search`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "text": {"type": "string"},
                    "kind": {"type": "string", "enum": plumb_api::SearchKind::NAMES, "description": "Only hits of this kind, a page at a time from offset"},
                    "offset": {"type": "integer", "description": "With kind: the hits to skip"},
                    "limit": {"type": "integer", "description": "Most names and most strings to list, or with kind most hits (default 50 each)"}
                },
                "required": ["text"]
            }
        },
        {
            "name": "read",
            "description": "The text form of a loaded resource, as plumb unpack writes it: BHAVs as SimAntics assembly (.sasm) with names from context, other coding resources as TOML. For a tree, syntax sima decompiles it. Same as `plumb resource read`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": key,
                    "syntax": {"type": "string", "enum": ["sima", "sasm", "sasm_exact"], "description": "For a tree: sima (decompiled), sasm (only what the game reads) or sasm_exact (byte for byte, the default)"},
                    "owner": {"type": "string", "description": "For a semi-global or global tree: the group of the object running it, in hex; without it, the tree is read for all its users"}
                },
                "required": ["key"]
            }
        },
        {
            "name": "resolve",
            "description": "A summary of what a URI names. A library (plumb:library/<group>): its trees, tables and the objects using it. An object (plumb:object/<GUID> or an OBJD key): catalog name, price, library, interactions with their trees, event hooks, trees, constant and string tables. A tree (plumb:tree/<group>/<instance> or a BHAV key): scope, owners, parameter names, what runs and calls it, what it calls. Any other key: where it comes from and its reference counts. Same as `plumb resource resolve`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "uri": {"type": "string", "description": "plumb:object/<GUID>, plumb:tree/<GROUP>/<INSTANCE>, plumb:library/<GROUP> or a key URI"},
                    "limit": {"type": "integer", "description": "Most callers and runs of a tree to list (default 50)"}
                },
                "required": ["uri"]
            }
        },
        {
            "name": "callers",
            "description": "The trees calling a tree, and theirs, to a depth, with the interactions and event hooks running each as leaves. Same as `plumb resource callers`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": tree,
                    "depth": {"type": "integer", "description": "Levels to follow (default 3)"}
                },
                "required": ["key"]
            }
        },
        {
            "name": "callees",
            "description": "The trees a tree calls, and theirs, to a depth; calls that depend on the running object are marked. Same as `plumb resource callees`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": tree,
                    "depth": {"type": "integer", "description": "Levels to follow (default 3)"}
                },
                "required": ["key"]
            }
        },
        {
            "name": "catalog",
            "description": "The Buy and Build mode categories with the number of loaded objects in each, and their paths for the objects tool; objects outside the catalog are under none. Multi-tile objects count once. Same as `plumb resource catalog`.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "objects",
            "description": "The loaded objects in a catalog category and its subcategories, by OBJD key with catalog name, price, the first pack that has it, library and nonzero needs ratings. Same as `plumb resource objects`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": {"type": "string", "description": "A path from the catalog tool, e.g. buy/seating or build/garden/trees; none for objects outside the catalog; every object if empty"},
                    "library": {"type": "string", "description": "Only the objects using this library: a group in hex or plumb:library/<GROUP>, from the libraries tool"},
                    "sort": {"type": "string", "enum": ["name", "price", "pack"], "description": "Default name"},
                    "desc": {"type": "boolean", "description": "Descending"},
                    "offset": {"type": "integer"},
                    "limit": {"type": "integer", "description": "Most objects to list (default 100)"}
                }
            }
        },
        {
            "name": "libraries",
            "description": "The semi-global libraries, the global group first, with their number of trees and of objects using them, and their plumb:library URIs for resolve and the objects tool. Same as `plumb resource libraries`.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "lua",
            "description": "The game's Lua engine API: functions whose name, namespace or class contains the query, with signature, effect (pure, frame_read, frame_write, error, runs_tree, world_read, world_write, ui), the Lua states that have it, and the errors it raises. Scripts run synchronously in primitive 0x7E and nothing yields. Same as `plumb resource lua`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Part of a function, namespace or class name, e.g. Lot, nBusiness, Inventory"},
                    "limit": {"type": "integer", "description": "Most functions to list (default 50)"}
                },
                "required": ["query"]
            }
        },
        {
            "name": "annotate",
            "description": "Annotates decompiled code: a comment on a node (#n15), or a name or type for a variable (#local[0]@n4), written to the tree's annotation file; or the tree's function name (#fn, field name), a parameter's name or type (#param[0]) or a result's type (#result[0]), written to its library declaration. Comments print above their nodes in Sima. An empty value removes the annotation. Same as `plumb resource annotate`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "address": {"type": "string", "description": "plumb:tree/<GROUP>/<INSTANCE>#n<node> for a node, #local[0]@n4 or #temp[1]@entry for a variable, as Sima tokens' targets give them"},
                    "field": {"type": "string", "enum": ["comment", "name", "type"]},
                    "value": {"type": "string", "description": "The text; empty or absent removes the annotation"}
                },
                "required": ["address", "field"]
            }
        },
        {
            "name": "game_mods",
            "description": "The mods installed in the game folder: every game package that isn't Maxis's, as known mods by name, replaced Maxis files, added packages, packages that are probably not Maxis's, and premade neighbourhoods, each with the signals behind the verdict and how sure it is. Same as `plumb resource game-mods`.",
            "inputSchema": {"type": "object", "properties": {}}
        },
        {
            "name": "history",
            "description": "A resource's versions across the expansion and stuff packs' copies of the files the game reads from the newest pack only (objects.package and others). Same as `plumb resource history`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": key,
                    "fields": {"type": "boolean", "description": "Also the fields that changed from version to version"}
                },
                "required": ["key"]
            }
        }
    ]);
    let mut tools = tools.as_array().cloned().unwrap_or_default();
    tools.extend(crate::saves::mcp::tools());
    Value::Array(tools)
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
        "tools/list" => Ok(json!({"tools": tools()})),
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

fn call(ws: &Arc<Workspace>, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let key = args.get("key").and_then(Value::as_str).unwrap_or_default();
    let fields = args.get("fields").and_then(Value::as_bool).unwrap_or(false);
    let answer = match name {
        "overrides" => ws.with_index(|index| Ok(text::overrides(&workspace::overrides(index, key, fields)?))),
        "lua" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or_default();
            let limit = limit(&args, 50);
            Ok(crate::lua::search(query, limit))
        }
        "annotate" => {
            let address = args.get("address").and_then(Value::as_str).unwrap_or_default();
            let field = args.get("field").and_then(Value::as_str).unwrap_or_default();
            let value = args.get("value").and_then(Value::as_str);
            ws.with_groups(|index, groups| {
                let done = crate::annotations::annotate(index, groups, ws.stores(), address, field, value)?;
                let _ = ws.events.send(plumb_api::Event::Annotated {
                    tree: done.tree.clone(),
                });
                Ok(format!("{} annotated in {}\n", done.tree, done.path))
            })
        }
        "history" => ws.with_index(|index| Ok(text::history(&workspace::pack_history(index, key, fields)?))),
        "read" => match args.get("syntax").and_then(Value::as_str) {
            None => ws.with_index(|index| Ok(text::resource_text(&workspace::read(index, key)?))),
            Some(syntax) => {
                let owner = args.get("owner").and_then(Value::as_str);
                ws.with_groups(|index, groups| {
                    Ok(text::source(&source::source(
                        index,
                        groups,
                        ws.sources(),
                        source::SourceRequest {
                            owner,
                            ..source::SourceRequest::new(key, syntax.parse()?)
                        },
                    )?))
                })
            }
        },
        "references" => {
            let limit = limit(&args, 200);
            ws.with_groups(|index, groups| Ok(text::references(&workspace::references(index, groups, key, limit)?)))
        }
        "resolve" => {
            let uri = args.get("uri").and_then(Value::as_str).unwrap_or_default();
            let limit = limit(&args, 50);
            ws.with_groups(|index, groups| Ok(entity::resolve(index, groups, uri, limit, DEFAULT_LANGUAGE)?.text()))
        }
        "callers" | "callees" => {
            let direction = if name == "callers" {
                Direction::Callers
            } else {
                Direction::Callees
            };
            let mut limits = CallLimits::default();
            if let Some(depth) = args.get("depth").and_then(Value::as_u64) {
                limits.depth = depth.clamp(1, 10) as u32;
            }
            ws.with_groups(|index, groups| {
                Ok(text::call_tree(&entity::calls(
                    index,
                    groups,
                    key,
                    direction,
                    limits,
                    DEFAULT_LANGUAGE,
                    None,
                )?))
            })
        }
        "catalog" => ws.catalog().map(|c| text::catalog(&catalog::categories(&c))),
        "game_mods" => ws
            .package_rows()
            .map(|rows| text::game_mods(&crate::game_mods::game_mods(&rows))),
        "objects" => (|| -> anyhow::Result<String> {
            let category = args.get("category").and_then(Value::as_str).unwrap_or_default();
            let sort = args.get("sort").and_then(Value::as_str).unwrap_or("name").parse()?;
            let desc = args.get("desc").and_then(Value::as_bool).unwrap_or(false);
            let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let limit = limit(&args, 100);
            let library = args
                .get("library")
                .and_then(Value::as_str)
                .map(catalog::parse_library)
                .transpose()?;
            let all = ws.catalog()?;
            let filter = catalog::Filter { category, library };
            let page = catalog::objects_in(&all, filter, sort, desc, offset, limit, DEFAULT_LANGUAGE);
            Ok(text::objects(category, &page))
        })(),
        "libraries" => ws.libraries().map(|l| text::libraries(&l)),
        "search" => {
            let query = args.get("text").and_then(Value::as_str).unwrap_or_default();
            let limit = limit(&args, 50);
            match args.get("kind").and_then(Value::as_str) {
                None => ws.with_groups(|index, groups| {
                    Ok(text::search(&workspace::search(
                        index,
                        groups,
                        query,
                        limit,
                        DEFAULT_LANGUAGE,
                    )?))
                }),
                Some(kind) => (|| {
                    let kind = kind.parse()?;
                    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
                    ws.with_groups(|index, groups| {
                        Ok(text::search_page(&workspace::search_kind(
                            index,
                            groups,
                            query,
                            kind,
                            offset,
                            limit,
                            DEFAULT_LANGUAGE,
                        )?))
                    })
                })(),
            }
        }
        _ => match crate::saves::mcp::call(ws, name, &args) {
            Some(answer) => answer,
            None => Err(anyhow::anyhow!("no tool {name}")),
        },
    };
    match answer {
        Ok(text) => json!({"content": [{"type": "text", "text": text}], "isError": false}),
        Err(e) => json!({"content": [{"type": "text", "text": format!("{e:#}")}], "isError": true}),
    }
}

/// The `limit` argument, `default` without one, and at most 10,000 like the HTTP routes.
fn limit(args: &Value, default: u64) -> usize {
    args.get("limit").and_then(Value::as_u64).unwrap_or(default).min(10_000) as usize
}

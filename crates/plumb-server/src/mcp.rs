//! The MCP server at `/mcp`: JSON-RPC over HTTP POST, each request answered with one JSON
//! response. Every tool returns the same text as its `plumb` subcommand.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::text;
use crate::workspace::{self, Workspace};

/// Protocol versions this server speaks, newest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Plumb reads The Sims 2's game data and installed mods. Resources are \
addressed by key URIs, plumb:TYPE/GROUP/INSTANCE in hex (plumb:BHAV/7FD46CD0/2042), with \
local:<file stem> as the group of a package's local resources.";

fn tools() -> Value {
    let key = json!({
        "type": "string",
        "description": "Key URI or TYPE/GROUP/INSTANCE[/RESOURCE] in hex, e.g. plumb:OBJD/7F03B3AF/41A7"
    });
    json!([
        {
            "name": "overrides",
            "description": "The copies of a resource the game loads, from the game and installed mods, the winning one first. Same as `plumb overrides`.",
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
            "name": "history",
            "description": "A resource's versions across the expansion and stuff packs' copies of the files the game reads from the newest pack only (objects.package and others). Same as `plumb history`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "key": key,
                    "fields": {"type": "boolean", "description": "Also the fields that changed from version to version"}
                },
                "required": ["key"]
            }
        }
    ])
}

/// The answer to one JSON-RPC message; `None` for a notification or a response.
pub fn handle(ws: &Arc<Workspace>, message: &Value) -> Option<Value> {
    let id = message.get("id").cloned()?;
    let method = message.get("method").and_then(Value::as_str)?;
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = VERSIONS.iter().find(|v| Some(**v) == asked).unwrap_or(&VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "plumb", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools()})),
        "tools/call" => Ok(call(ws, &params)),
        _ => Err((-32601, format!("no method {method}"))),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    })
}

fn call(ws: &Arc<Workspace>, params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let key = args.get("key").and_then(Value::as_str).unwrap_or_default();
    let fields = args.get("fields").and_then(Value::as_bool).unwrap_or(false);
    let answer = match name {
        "overrides" => ws.with_index(|index| Ok(text::overrides(&workspace::overrides(index, key, fields)?))),
        "history" => ws.with_index(|index| Ok(text::history(&workspace::pack_history(index, key, fields)?))),
        _ => Err(anyhow::anyhow!("no tool {name}")),
    };
    match answer {
        Ok(text) => json!({"content": [{"type": "text", "text": text}], "isError": false}),
        Err(e) => json!({"content": [{"type": "text", "text": format!("{e:#}")}], "isError": true}),
    }
}

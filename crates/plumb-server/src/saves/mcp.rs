//! The save read tools of the MCP server, each with its `plumb resource` command:
//! `hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`, `lot`, `save_check`.

use serde_json::{Value, json};

use super::{SimFilter, text};
use crate::workspace::Workspace;

pub(crate) fn tools() -> Vec<Value> {
    let uri = |what: &str, example: &str| json!({"type": "string", "description": format!("{what}, e.g. {example}; ?template=<pack> reads a Maxis template")});
    let hood = uri(
        "A neighbourhood's URI or folder ID",
        "plumb:hood/N001 or N001_University001",
    );
    let sim = uri("A sim's URI", "plumb:sim/N001/0x0012 (the NID)");
    let entity = |name: &str, description: &str, arg: &Value| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": {"type": "object", "properties": {"uri": arg}, "required": ["uri"]}
        })
    };
    vec![
        json!({
            "name": "hoods",
            "description": "The user's neighbourhoods and their sub-neighbourhoods, then the install's Maxis templates, by URI and name. Saves are read in place and never written. Same as `plumb resource hoods`.",
            "inputSchema": {
                "type": "object",
                "properties": {"templates": {"type": "boolean", "description": "Also the templates (default true)"}}
            }
        }),
        entity(
            "hood",
            "A neighbourhood or sub-neighbourhood: name, type, families with funds, members and home lot, lots, counts and resources that don't parse. Same as `plumb resource hood`.",
            &hood,
        ),
        json!({
            "name": "sims",
            "description": "A neighbourhood's sims by NID with name, age, gender, family, career and whether they have a character file. Same as `plumb resource sims`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "uri": hood,
                    "family": {"type": "integer", "description": "Only this family's members"},
                    "lot": {"type": "integer", "description": "Only the family living on this lot"},
                    "offset": {"type": "integer"},
                    "limit": {"type": "integer", "description": "Most sims to list (default 1000)"}
                },
                "required": ["uri"]
            }
        }),
        entity(
            "sim",
            "A sim's sheet from its SDSC and character file: names, family, age, aspiration, career, personality with genetic values, skills, interests, motive decay rates (the SDSC holds no motive levels), its copies in sub-neighbourhoods and every nonzero person-data word by name. Same as `plumb resource sim`.",
            &sim,
        ),
        entity(
            "relationships",
            "A sim's relationships both ways (daily/lifetime values, flags, family relation) and its family ties. Same as `plumb resource relationships`.",
            &sim,
        ),
        entity(
            "memories",
            "A sim's memories and gossip with object names and subjects, then its tokens and inventory. Same as `plumb resource memories`.",
            &sim,
        ),
        entity(
            "lots",
            "A neighbourhood's lots with name, type, size, resident family and owner. Same as `plumb resource lots`.",
            &hood,
        ),
        entity(
            "lot",
            "A lot's description: name, type, size, roads, position, family and residents, owner, apartment sub-lots and lot package. Same as `plumb resource lot`.",
            &uri("A lot's URI", "plumb:lot/N001/11"),
        ),
        entity(
            "save_check",
            "The invariants over a neighbourhood package, read-only: each decoded resource parses and serialises back to its bytes, and references between sims, families, relationships, ties, memories, lots and genetics resolve. Same as `plumb resource save-check`.",
            &hood,
        ),
    ]
}

/// The answer of save tool `name`, `None` if it isn't one.
pub(crate) fn call(ws: &Workspace, name: &str, args: &Value) -> Option<anyhow::Result<String>> {
    let uri = args.get("uri").and_then(Value::as_str).unwrap_or_default();
    let number = |key: &str| args.get(key).and_then(Value::as_u64);
    let names = || ws.object_names().unwrap_or_default();
    let saves = &ws.saves;
    Some(match name {
        "hoods" => {
            let templates = args.get("templates").and_then(Value::as_bool).unwrap_or(true);
            Ok(text::hoods(&saves.hoods(templates)))
        }
        "hood" => saves.hood(uri).map(|h| text::hood(&h)),
        "sims" => {
            let filter = SimFilter {
                family: number("family").map(|n| n as u32),
                lot: number("lot").map(|n| n as u32),
            };
            let offset = number("offset").unwrap_or(0) as usize;
            let limit = number("limit").unwrap_or(1000).min(10_000) as usize;
            saves.sims(uri, filter, &names(), offset, limit).map(|p| text::sims(&p))
        }
        "sim" => saves.sim(uri, &names()).map(|s| text::sim(&s)),
        "relationships" => saves.relationships(uri).map(|r| text::relationships(&r)),
        "memories" => saves.memories(uri, &names()).map(|m| text::memories(&m)),
        "lots" => saves.lots(uri).map(|l| text::lots(&l)),
        "lot" => saves.lot(uri).map(|l| text::lot(&l)),
        "save_check" => saves.check(uri).map(|c| text::check(&c)),
        _ => return None,
    })
}

//! The save read tools of the MCP server, each with its `plumb resource` command:
//! `hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`, `lot`, `save_check`.

use std::sync::Arc;

use plumb_api::{HoodRequest, HoodsRequest, LotRequest, SimRequest, SimsRequest};

use super::{ObjectNames, SimFilter, text};
use crate::mcp::{Http, Tool, tool};
use crate::workspace::Workspace;

fn names(ws: &Workspace) -> Arc<ObjectNames> {
    ws.object_names().unwrap_or_default()
}

pub(crate) fn tools() -> Vec<Tool> {
    vec![
        tool(
            "hoods",
            Http::Query,
            "The user's neighbourhoods and their sub-neighbourhoods, then the install's Maxis templates, by URI and name. Saves are read in place and never written. Same as `plumb resource hoods`.",
            |ws, a: HoodsRequest| Ok(text::hoods(&ws.saves.hoods(a.templates))),
        ),
        tool(
            "hood",
            Http::Query,
            "A neighbourhood or sub-neighbourhood: name, type, families with funds, members and home lot, lots, counts and resources that don't parse. Same as `plumb resource hood`.",
            |ws, a: HoodRequest| ws.saves.hood(&a.address()).map(|h| text::hood(&h)),
        ),
        tool(
            "sims",
            Http::Query,
            "A neighbourhood's sims by NID with name, age, gender, family, career and whether they have a character file. Same as `plumb resource sims`.",
            |ws, a: SimsRequest| {
                let filter = SimFilter {
                    family: a.family,
                    lot: a.lot,
                };
                let offset = usize::try_from(a.offset).unwrap_or(usize::MAX);
                let page = ws
                    .saves
                    .sims(&a.address(), filter, &names(ws), offset, a.limit.as_usize())?;
                Ok(text::sims(&page))
            },
        ),
        tool(
            "sim",
            Http::Query,
            "A sim's sheet from its SDSC and character file: names, family, age, aspiration, career, personality with genetic values, skills, interests, motive decay rates (the SDSC holds no motive levels), its copies in sub-neighbourhoods and every nonzero person-data word by name. Same as `plumb resource sim`.",
            |ws, a: SimRequest| ws.saves.sim(&a.address(), &names(ws)).map(|s| text::sim(&s)),
        ),
        tool(
            "relationships",
            Http::Query,
            "A sim's relationships both ways (daily/lifetime values, flags, family relation) and its family ties. Same as `plumb resource relationships`.",
            |ws, a: SimRequest| ws.saves.relationships(&a.address()).map(|r| text::relationships(&r)),
        ),
        tool(
            "memories",
            Http::Query,
            "A sim's memories and gossip with object names and subjects, then its tokens and inventory. Same as `plumb resource memories`.",
            |ws, a: SimRequest| ws.saves.memories(&a.address(), &names(ws)).map(|m| text::memories(&m)),
        ),
        tool(
            "lots",
            Http::Query,
            "A neighbourhood's lots with name, type, size, resident family and owner. Same as `plumb resource lots`.",
            |ws, a: HoodRequest| ws.saves.lots(&a.address()).map(|l| text::lots(&l)),
        ),
        tool(
            "lot",
            Http::Query,
            "A lot's description: name, type, size, roads, position, family and residents, owner, apartment sub-lots and lot package. Same as `plumb resource lot`.",
            |ws, a: LotRequest| ws.saves.lot(&a.address()).map(|l| text::lot(&l)),
        ),
        tool(
            "save_check",
            Http::Query,
            "The invariants over a neighbourhood package, read-only: each decoded resource parses and serialises back to its bytes, and references between sims, families, relationships, ties, memories, lots and genetics resolve. Same as `plumb resource save-check`.",
            |ws, a: HoodRequest| ws.saves.check(&a.address()).map(|c| text::check(&c)),
        ),
    ]
}

//! `plumb resource hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`, `lot`,
//! `save-check`, `save-copies` and `save-diff`: the neighbourhoods, read in place and never written. Each parses into the
//! `plumb-api` request type of the MCP tool of the same name and prints what the tool answers,
//! from the same renderer, or with `--json` the `plumb-api` type. Design: `docs/save-editing.md`.

use anyhow::Result;
use clap::Subcommand;
use plumb_api::{HoodRequest, HoodsRequest, LotRequest, SaveCopiesRequest, SaveCopyRef, SimRequest, SimsRequest};
use plumb_server::saves::{ObjectNames, SimFilter, text};

use super::Out;
use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// The user's neighbourhoods and their sub-neighbourhoods, then the install's templates.
    Hoods(HoodsRequest),
    /// A neighbourhood: families, lots, sub-neighbourhoods and counts.
    Hood(HoodRequest),
    /// A neighbourhood's sims.
    Sims(SimsRequest),
    /// A sim's sheet.
    Sim(SimRequest),
    /// A sim's relationships both ways, with its family ties.
    #[command(visible_alias = "rels")]
    Relationships(SimRequest),
    /// A sim's memories and gossip, then its tokens and inventory.
    Memories(SimRequest),
    /// A neighbourhood's lots.
    Lots(HoodRequest),
    /// A lot's description.
    Lot(LotRequest),
    /// The invariants over a neighbourhood package, read-only.
    #[command(alias = "save_check")]
    SaveCheck(HoodRequest),
    /// The working copies of neighbourhoods.
    #[command(alias = "save_copies")]
    SaveCopies(SaveCopiesRequest),
    /// A working copy's edits as field diffs.
    #[command(alias = "save_diff")]
    SaveDiff(SaveCopyRef),
}

impl Command {
    pub fn run(self, cx: &Context, out: Out) -> Result<()> {
        let saves = cx.saves()?;
        match self {
            Self::Hoods(a) => out.print(&saves.hoods(a.templates), |h| text::hoods(h)),
            Self::Hood(a) => out.print(&saves.hood(&a.address())?, text::hood),
            Self::Sims(a) => {
                let filter = SimFilter {
                    family: a.family,
                    lot: a.lot,
                };
                let offset = usize::try_from(a.offset).unwrap_or(usize::MAX);
                let page = saves.sims(&a.address(), filter, &names(cx), offset, a.limit.as_usize())?;
                out.print(&page, text::sims)
            }
            Self::Sim(a) => out.print(&saves.sim(&a.address(), &names(cx))?, text::sim),
            Self::Relationships(a) => out.print(&saves.relationships(&a.address())?, text::relationships),
            Self::Memories(a) => out.print(&saves.memories(&a.address(), &names(cx))?, text::memories),
            Self::Lots(a) => out.print(&saves.lots(&a.address())?, |l| text::lots(l)),
            Self::Lot(a) => out.print(&saves.lot(&a.address())?, text::lot),
            Self::SaveCheck(a) => out.print(&saves.check(&a.address())?, text::check),
            Self::SaveCopies(a) => out.print(&saves.copies(a.hood.as_deref())?, |c| text::copies(c)),
            Self::SaveDiff(a) => out.print(&saves.diff(&a.copy)?, text::diff),
        }
    }

    /// The arguments of the MCP tool this command is, as JSON with every default filled in.
    #[cfg(test)]
    pub fn arguments(&self) -> Option<serde_json::Value> {
        match self {
            Self::Hoods(a) => serde_json::to_value(a).ok(),
            Self::Sims(a) => serde_json::to_value(a).ok(),
            Self::Hood(a) | Self::Lots(a) | Self::SaveCheck(a) => serde_json::to_value(a).ok(),
            Self::Sim(a) | Self::Relationships(a) | Self::Memories(a) => serde_json::to_value(a).ok(),
            Self::Lot(a) => serde_json::to_value(a).ok(),
            Self::SaveCopies(a) => serde_json::to_value(a).ok(),
            Self::SaveDiff(a) => serde_json::to_value(a).ok(),
        }
    }
}

/// Object names by GUID from the game index; none without one.
fn names(cx: &Context) -> ObjectNames {
    let read = || -> Result<ObjectNames> {
        let index = cx.setup()?.paths.open()?;
        Ok(plumb_server::catalog::Catalog::read(&index)?.names_by_guid())
    };
    read().unwrap_or_default()
}

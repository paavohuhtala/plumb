//! `plumb resource hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`, `lot` and
//! `save-check`: the neighbourhoods, read in place and never written. Each parses into the
//! `plumb-api` request type of the MCP tool of the same name and prints what the tool answers,
//! from the same renderer, or with `--json` the `plumb-api` type. Design: `docs/save-editing.md`.

use anyhow::Result;
use clap::{Args, Subcommand};
use plumb_api::{HoodRequest, HoodsRequest, LotRequest, SimRequest, SimsRequest};
use plumb_server::saves::{ObjectNames, Saves, SimFilter, text};

use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// The user's neighbourhoods and their sub-neighbourhoods, then the install's templates.
    Hoods {
        #[command(flatten)]
        args: HoodsRequest,
        #[command(flatten)]
        out: Out,
    },
    /// A neighbourhood: families, lots, sub-neighbourhoods and counts.
    Hood {
        #[command(flatten)]
        args: HoodRequest,
        #[command(flatten)]
        out: Out,
    },
    /// A neighbourhood's sims.
    Sims {
        #[command(flatten)]
        args: SimsRequest,
        #[command(flatten)]
        out: Out,
    },
    /// A sim's sheet.
    Sim {
        #[command(flatten)]
        args: SimRequest,
        #[command(flatten)]
        out: Out,
    },
    /// A sim's relationships both ways, with its family ties.
    #[command(visible_alias = "rels")]
    Relationships {
        #[command(flatten)]
        args: SimRequest,
        #[command(flatten)]
        out: Out,
    },
    /// A sim's memories and gossip, then its tokens and inventory.
    Memories {
        #[command(flatten)]
        args: SimRequest,
        #[command(flatten)]
        out: Out,
    },
    /// A neighbourhood's lots.
    Lots {
        #[command(flatten)]
        args: HoodRequest,
        #[command(flatten)]
        out: Out,
    },
    /// A lot's description.
    Lot {
        #[command(flatten)]
        args: LotRequest,
        #[command(flatten)]
        out: Out,
    },
    /// The invariants over a neighbourhood package, read-only.
    #[command(alias = "save_check")]
    SaveCheck {
        #[command(flatten)]
        args: HoodRequest,
        #[command(flatten)]
        out: Out,
    },
}

#[derive(Args)]
pub struct Out {
    /// The `plumb-api` answer as JSON.
    #[arg(long)]
    json: bool,
}

impl Out {
    fn print<T: serde::Serialize>(&self, value: &T, text: impl Fn(&T) -> String) -> Result<()> {
        if self.json {
            println!("{}", serde_json::to_string_pretty(value)?);
        } else {
            print!("{}", text(value));
        }
        Ok(())
    }
}

impl Command {
    pub fn run(self, cx: &Context) -> Result<()> {
        let config = cx.config()?;
        let saves = Saves::new(&config.game_dir, config.user_dir.as_deref());
        match self {
            Self::Hoods { args, out } => out.print(&saves.hoods(args.templates), |h| text::hoods(h)),
            Self::Hood { args, out } => out.print(&saves.hood(&args.address())?, text::hood),
            Self::Sims { args, out } => {
                let filter = SimFilter {
                    family: args.family,
                    lot: args.lot,
                };
                let offset = usize::try_from(args.offset).unwrap_or(usize::MAX);
                let page = saves.sims(&args.address(), filter, &names(cx), offset, args.limit.as_usize())?;
                out.print(&page, text::sims)
            }
            Self::Sim { args, out } => out.print(&saves.sim(&args.address(), &names(cx))?, text::sim),
            Self::Relationships { args, out } => out.print(&saves.relationships(&args.address())?, text::relationships),
            Self::Memories { args, out } => out.print(&saves.memories(&args.address(), &names(cx))?, text::memories),
            Self::Lots { args, out } => out.print(&saves.lots(&args.address())?, |l| text::lots(l)),
            Self::Lot { args, out } => out.print(&saves.lot(&args.address())?, text::lot),
            Self::SaveCheck { args, out } => out.print(&saves.check(&args.address())?, text::check),
        }
    }

    /// The arguments of the MCP tool this command is, as JSON with every default filled in.
    #[cfg(test)]
    pub fn arguments(&self) -> Option<serde_json::Value> {
        match self {
            Self::Hoods { args, .. } => serde_json::to_value(args).ok(),
            Self::Sims { args, .. } => serde_json::to_value(args).ok(),
            Self::Hood { args, .. } | Self::Lots { args, .. } | Self::SaveCheck { args, .. } => {
                serde_json::to_value(args).ok()
            }
            Self::Sim { args, .. } | Self::Relationships { args, .. } | Self::Memories { args, .. } => {
                serde_json::to_value(args).ok()
            }
            Self::Lot { args, .. } => serde_json::to_value(args).ok(),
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

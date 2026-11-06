//! `plumb resource hoods`, `hood`, `sims`, `sim`, `relationships`, `memories`, `lots`, `lot` and
//! `save-check`: the neighbourhoods, read in place and never written. Each prints what the MCP
//! tool of the same name answers, from the same renderer, or with `--json` the `plumb-api` type.
//! Design: `docs/save-editing.md`.

use anyhow::Result;
use clap::{Args, Subcommand};
use plumb_server::saves::{ObjectNames, Saves, SimFilter, text};

use crate::context::Context;

#[derive(Subcommand)]
pub enum Command {
    /// The user's neighbourhoods and their sub-neighbourhoods, then the install's templates.
    Hoods {
        /// Only the user's neighbourhoods.
        #[arg(long)]
        no_templates: bool,
        #[command(flatten)]
        out: Out,
    },
    /// A neighbourhood: families, lots, sub-neighbourhoods and counts.
    Hood {
        /// `plumb:hood/N001`, `N001`, `N001_University001`, `U001?template=EP1`.
        hood: String,
        #[command(flatten)]
        out: Out,
    },
    /// A neighbourhood's sims.
    Sims {
        /// `plumb:hood/N001` or `N001`.
        hood: String,
        /// Only this family's members.
        #[arg(long)]
        family: Option<u32>,
        /// Only the family living on this lot.
        #[arg(long)]
        lot: Option<u32>,
        #[arg(long, default_value_t = 0)]
        offset: usize,
        /// Most sims to list.
        #[arg(long, default_value_t = 1000)]
        limit: usize,
        #[command(flatten)]
        out: Out,
    },
    /// A sim's sheet.
    Sim {
        /// `plumb:sim/N001/0x0012` or `N001/0x12`.
        sim: String,
        #[command(flatten)]
        out: Out,
    },
    /// A sim's relationships both ways, with its family ties.
    #[command(visible_alias = "rels")]
    Relationships {
        /// `plumb:sim/N001/0x0012` or `N001/0x12`.
        sim: String,
        #[command(flatten)]
        out: Out,
    },
    /// A sim's memories and gossip, then its tokens and inventory.
    Memories {
        /// `plumb:sim/N001/0x0012` or `N001/0x12`.
        sim: String,
        #[command(flatten)]
        out: Out,
    },
    /// A neighbourhood's lots.
    Lots {
        /// `plumb:hood/N001` or `N001`.
        hood: String,
        #[command(flatten)]
        out: Out,
    },
    /// A lot's description.
    Lot {
        /// `plumb:lot/N001/11` or `N001/11`.
        lot: String,
        #[command(flatten)]
        out: Out,
    },
    /// The invariants over a neighbourhood package, read-only.
    #[command(alias = "save_check")]
    SaveCheck {
        /// `plumb:hood/N001` or `N001`.
        hood: String,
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
            Self::Hoods { no_templates, out } => out.print(&saves.hoods(!no_templates), |h| text::hoods(h)),
            Self::Hood { hood, out } => out.print(&saves.hood(&hood)?, text::hood),
            Self::Sims {
                hood,
                family,
                lot,
                offset,
                limit,
                out,
            } => {
                let page = saves.sims(&hood, SimFilter { family, lot }, &names(cx), offset, limit)?;
                out.print(&page, text::sims)
            }
            Self::Sim { sim, out } => out.print(&saves.sim(&sim, &names(cx))?, text::sim),
            Self::Relationships { sim, out } => out.print(&saves.relationships(&sim)?, text::relationships),
            Self::Memories { sim, out } => out.print(&saves.memories(&sim, &names(cx))?, text::memories),
            Self::Lots { hood, out } => out.print(&saves.lots(&hood)?, |l| text::lots(l)),
            Self::Lot { lot, out } => out.print(&saves.lot(&lot)?, text::lot),
            Self::SaveCheck { hood, out } => out.print(&saves.check(&hood)?, text::check),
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

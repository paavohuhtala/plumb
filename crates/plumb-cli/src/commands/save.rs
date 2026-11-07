//! `plumb save`: working copies of neighbourhoods. A copy is a snapshot in Plumb's data
//! directory that edits apply to; the user's neighbourhood is only read. Each command is the
//! `save_*` MCP tool of the same operation and prints what the tool answers, from the same
//! renderer, or with `--json` the `plumb-api` type the daemon's route returns. Design:
//! `docs/save-editing.md`.

use anyhow::{Context as _, Result, bail};
use clap::{Args, Subcommand};
use plumb_api as api;
use plumb_save::{Address, Source};
use plumb_server::saves::text;

use super::Out;
use crate::context::Context;

#[derive(Args)]
pub struct Save {
    /// Print the `plumb-api` answer as JSON, the type the daemon's route returns.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// A new working copy of a neighbourhood or a Maxis template.
    Copy(api::SaveCopyRequest),
    /// The working copies, with their edit counts and whether their neighbourhood has changed.
    #[command(visible_alias = "list")]
    Ls(api::SaveCopiesRequest),
    /// Set a field on a working copy: `plumb save set sim/N001/0x12?copy=ID skills.cooking 1000`.
    Set(Set),
    /// A copy's edits as field diffs.
    Diff(api::SaveCopyRef),
    /// The invariants over every package of a copy, its edits included.
    Check(api::SaveCopyRef),
    /// Move a copy onto the neighbourhood as it is now, replaying the edits that still apply.
    Rebase(api::SaveCopyRef),
    /// Delete a copy.
    Discard(api::SaveCopyRef),
}

#[derive(Args)]
struct Set {
    /// The entity: `sim/N001/0x12`, `relationship/N001/0x12/0x15` or `family/N001/3`, with
    /// `?copy=<id>` or `--copy`.
    address: String,
    /// `skills.cooking` and the like on a sim, `daily` or `lifetime` on a relationship, `funds`
    /// on a family.
    field: String,
    /// The new value, in the field's units: 0 to 1000 for a sim's, 100 per displayed point.
    #[arg(allow_negative_numbers = true)]
    value: i32,
    /// The working copy, if the address names none.
    #[arg(long)]
    copy: Option<String>,
}

impl Save {
    pub fn run(self, cx: &Context) -> Result<()> {
        let out = Out { json: self.json };
        let saves = cx.saves()?;
        match self.command {
            Command::Copy(a) => out.print(&saves.copy(&a.address())?, text::copy),
            Command::Ls(a) => out.print(&saves.copies(a.hood.as_deref())?, |c| text::copies(c)),
            Command::Set(a) => {
                let (copy, target) = a.split()?;
                let edit = api::SaveEditRequest {
                    target,
                    field: a.field,
                    value: a.value,
                };
                out.print(&saves.edit(&copy, &[edit])?, text::edited)
            }
            Command::Diff(a) => out.print(&saves.diff(&a.copy)?, text::diff),
            Command::Check(a) => {
                let hood = saves.hood(&saves.copy_summary(&a.copy)?.hood)?;
                let uris = std::iter::once(hood.uri.clone()).chain(hood.subhoods.iter().map(|s| s.uri.clone()));
                let checks = uris.map(|uri| saves.check(&uri)).collect::<Result<Vec<_>>>()?;
                let failed = checks
                    .iter()
                    .any(|c| c.problems.iter().any(|p| p.severity == api::Severity::Error));
                out.print(&checks, |checks| {
                    checks.iter().map(text::check).collect::<Vec<_>>().join("\n")
                })?;
                if failed {
                    bail!("copy {} has errors", a.copy);
                }
                Ok(())
            }
            Command::Rebase(a) => out.print(&saves.rebase(&a.copy)?, text::rebased),
            Command::Discard(a) => out.print(&saves.discard(&a.copy)?, text::copy),
        }
    }
}

impl Set {
    /// The copy the edit is on and the target without its query.
    fn split(&self) -> Result<(String, String)> {
        let address: Address = self
            .address
            .parse()
            .with_context(|| format!("{} isn't a sim, relationship or family address", self.address))?;
        let named = match &address.hood().source {
            Source::Copy(id) => Some(id.clone()),
            Source::User => None,
            Source::Template(_) => bail!("templates can't be edited; copy one first"),
        };
        let copy = match (&self.copy, named) {
            (Some(given), Some(named)) if *given != named => {
                bail!("{} names copy {named}, not {given}", self.address)
            }
            (Some(c), _) => c.clone(),
            (None, Some(c)) => c,
            (None, None) => bail!("which copy? give --copy <id> or ?copy=<id> in the address"),
        };
        let bare = self.address.split('?').next().unwrap_or_default().to_owned();
        Ok((copy, bare))
    }
}

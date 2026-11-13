//! `plumb game errors`: the VM errors the running game has raised, from the plugin's store, with
//! the stack of each placed in the game index (`docs/debugger.md`).

use anyhow::Result;
use clap::Args;
use plumb_api::GameErrorsRequest;
use plumb_server::game::{self, Pipe};

use crate::commands::Out;
use crate::context::Context;

#[derive(Args)]
pub struct Errors {
    #[command(flatten)]
    request: GameErrorsRequest,
    /// Print the `plumb-api` GameErrors the daemon's route returns.
    #[arg(long)]
    json: bool,
}

impl Errors {
    pub(super) fn run(self, cx: &Context) -> Result<()> {
        let errors = match game::fetch(&mut Pipe::new(self.request.process), &self.request)? {
            Some(reply) => {
                let index = cx.setup()?.paths.open()?;
                game::resolve(&index, &index.groups()?, reply)?
            }
            None => game::no_game(),
        };
        Out { json: self.json }.print(&errors, game::text)
    }

    /// The arguments of the MCP tool this command is, with every default filled in.
    #[cfg(test)]
    pub(super) fn arguments(&self) -> Option<serde_json::Value> {
        serde_json::to_value(&self.request).ok()
    }
}

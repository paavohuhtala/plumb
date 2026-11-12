//! `plumb game`: start the game on a scratch copy of the user data and drive it through the
//! plugin's control channel (`docs/research/game-automation.md`, `docs/debugger.md#control-channel`).
//!
//! The user's documents folder is only read: every file the game writes goes to the scratch
//! folder, and the only file written to the install is the plugin in the loader's `mods` folder.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::Subcommand;
use serde_json::json;

use crate::context::Context;

mod client;
mod control;
mod differential;
mod errors;
mod harness;
mod install;
mod profile;
mod results;
mod run;
mod screenshot;
mod session;
mod state;
mod stop;
mod suite;
mod test;
mod user_data;

use client::{Client, running_pipes};
use control::{Mode, Speed, set_speed};
use suite::{Suite, SuiteTest};
use user_data::{Snapshot, changes, snapshot};

#[derive(Subcommand)]
pub enum Command {
    /// Start the game on a scratch copy of a neighbourhood and drive it to a lot, mode and speed.
    Run(run::Run),
    /// The running game's state.
    State,
    /// Run a cheat console line in the running game.
    Cheat { line: String },
    /// Switch the lot mode in the running game.
    Mode { mode: Mode },
    /// Set the game speed in the running game, switching the lot to Live mode first.
    Speed { speed: Speed },
    /// Save the running game's next frame as a PNG.
    Screenshot { out: PathBuf },
    /// Run an in-game test suite on a fresh scratch copy of a neighbourhood, then quit and delete it.
    Test(test::Test),
    /// Quit the running game without saving.
    Stop,
    /// The VM errors the running game has raised, with the stack of each and the nodes the thread
    /// ran up to it.
    Errors(errors::Errors),
}

impl Command {
    pub fn run(self, cx: &Context) -> Result<()> {
        match self {
            Self::Run(run) => run.run(cx),
            Self::State => state::print(),
            Self::Cheat { line } => {
                Client::connect_running()?.request(json!({ "cmd": "cheat", "line": line }))?;
                Ok(())
            }
            Self::Mode { mode } => control::switch_mode(&mut Client::connect_running()?, mode, Duration::from_secs(60)),
            Self::Speed { speed } => control::speed(speed),
            Self::Screenshot { out } => screenshot::run(cx, &out),
            Self::Test(test) => test.run(cx),
            Self::Stop => stop::run(Client::connect_running()?),
            Self::Errors(errors) => errors.run(cx),
        }
    }

    /// The arguments of the MCP tool this command is, as JSON with every default filled in;
    /// `None` for a command that is no tool.
    #[cfg(test)]
    pub fn arguments(&self) -> Option<serde_json::Value> {
        match self {
            Self::Errors(errors) => errors.arguments(),
            _ => None,
        }
    }
}

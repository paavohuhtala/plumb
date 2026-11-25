mod commands;
mod config;
mod context;
mod corpus;
mod paths;
mod process;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::commands::{
    clone, daemon, fmt, game, index, lsp, lua, mods, package, project, resource, save, survey, workshop,
};
use crate::context::Context;

#[derive(Parser)]
#[command(name = "plumb", about = "Plumb, a modding toolchain for The Sims 2")]
struct Cli {
    /// Config file with machine-specific paths (default: $PLUMB_CONFIG or ./plumb.local.toml).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Game index file (default: one per install in the user cache directory; the user-content
    /// index goes next to it).
    #[arg(long, global = true)]
    db: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

/// The top-level commands, in the order help lists them: the project loop, then groups by what
/// they act on, then the entry points editors and agents run.
#[derive(Subcommand)]
enum Command {
    Unpack(project::Unpack),
    Build(project::Build),
    Check(project::Check),
    Convert(project::Convert),
    Fmt(fmt::Fmt),
    Set(project::Set),
    Extract(workshop::Extract),
    Clone(clone::Clone),
    Fork(clone::Fork),
    Revert(clone::Revert),
    /// One resource in the effective view of the game and installed mods.
    #[command(visible_alias = "res")]
    Resource(resource::Resource),
    /// Working copies of neighbourhoods and their edits.
    Save(save::Save),
    /// Package files on disk, without the install or the indexes.
    #[command(subcommand, visible_alias = "pkg")]
    Package(package::Command),
    /// The game index and the user-content index.
    #[command(subcommand)]
    Index(index::Command),
    /// The daemon serving the indexes to the web UI and agents.
    #[command(subcommand)]
    Daemon(daemon::Command),
    Ide(daemon::Ide),
    /// An MCP server on stdio for agents: forwards to the daemon, starting it if none is running.
    Mcp,
    /// The language server for mod sources on stdio: forwards to the daemon, starting it if none
    /// is running.
    Lsp,
    Survey(survey::Survey),
    /// The game's Lua: stubs for the engine API.
    #[command(subcommand)]
    Lua(lua::Command),
    /// The running game: start it on scratch user data and drive it.
    #[command(subcommand)]
    Game(game::Command),
    /// Installs, profiles and the mods they load: Plumb Launcher's commands.
    #[command(subcommand)]
    Mods(mods::Command),
    /// `daemon run`, the command line MCP proxies of older builds start the daemon with.
    #[command(hide = true)]
    Serve(daemon::Run),
    /// `daemon stop`.
    #[command(hide = true)]
    Stop,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cx = Context::new(cli.config, cli.db);
    match cli.command {
        Command::Unpack(c) => c.run(&cx),
        Command::Build(c) => c.run(&cx),
        Command::Check(c) => c.run(&cx),
        Command::Convert(c) => c.run(&cx),
        Command::Fmt(c) => c.run(&cx),
        Command::Set(c) => c.run(&cx),
        Command::Extract(c) => c.run(&cx),
        Command::Clone(c) => c.run(&cx),
        Command::Fork(c) => c.run(&cx),
        Command::Revert(c) => c.run(&cx),
        Command::Resource(c) => c.run(&cx),
        Command::Save(c) => c.run(&cx),
        Command::Package(c) => c.run(&cx),
        Command::Index(c) => c.run(&cx),
        Command::Daemon(c) => c.run(&cx),
        Command::Ide(c) => c.run(&cx),
        Command::Mcp => daemon::mcp(&cx),
        Command::Lsp => lsp::run(&cx),
        Command::Survey(c) => c.run(&cx),
        Command::Lua(c) => c.run(&cx),
        Command::Game(c) => c.run(&cx),
        Command::Mods(c) => c.run(&cx),
        Command::Serve(c) => c.run(&cx),
        Command::Stop => daemon::stop(&cx),
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    use super::Cli;

    #[test]
    fn commands_are_well_formed() {
        Cli::command().debug_assert();
    }

    /// Every MCP tool has a `plumb resource` command of the same name, printing the same text,
    /// except the tools that write.
    #[test]
    fn every_mcp_tool_has_a_resource_command() {
        let cli = Cli::command();
        let resource = cli.find_subcommand("resource").unwrap();
        let save = cli.find_subcommand("save").unwrap();
        for tool in plumb_server::mcp_tool_names() {
            // Tools that change a working copy are `plumb save` commands, those that write source
            // trees top-level ones.
            if plumb_server::cloning::WRITE_TOOLS.contains(&tool.as_str()) {
                assert!(
                    cli.find_subcommand(&tool).is_some(),
                    "MCP tool {tool} has no `plumb {tool}`"
                );
                continue;
            }
            if let Some((_, verb)) = plumb_server::game::GAME_TOOLS.iter().find(|(t, _)| *t == tool) {
                let game = cli.find_subcommand("game").unwrap();
                assert!(
                    game.find_subcommand(verb).is_some(),
                    "MCP tool {tool} has no `plumb game {verb}`"
                );
                continue;
            }
            match plumb_server::saves::WRITE_TOOLS.iter().find(|(t, _)| *t == tool) {
                Some((_, verb)) => assert!(
                    save.find_subcommand(verb).is_some(),
                    "MCP tool {tool} has no `plumb save {verb}`"
                ),
                None => assert!(
                    resource.find_subcommand(&tool).is_some(),
                    "MCP tool {tool} has no `plumb resource {tool}`"
                ),
            }
        }
    }
}

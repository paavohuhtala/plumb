//! `plumb game run`: start the game on a scratch copy of a neighbourhood and drive it to a lot,
//! mode and speed. `plumb game test` launches through the same steps.

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use clap::Args;
use serde_json::json;

use super::client::wait_for;
use super::install::{LAUNCHER, default_plugin, deploy_plugin, launcher_dir};
use super::session::Scratch;
use super::state::{self, STATE_NEIGHBORHOOD, on_lot, state_id};
use super::user_data::{prepare_user_data, write_startup_cheats};
use super::{Client, Mode, Speed, control, profile, running_pipes};
use crate::context::Context;

/// Nodes of history per thread a run keeps; the plugin's own default for play is none.
pub(super) const DEFAULT_HISTORY: u32 = 256;

/// `loadLot` is registered only with testing cheats on.
const TESTING_CHEATS: &str = "boolProp testingCheatsEnabled true";

#[derive(Args)]
pub struct Run {
    /// The neighbourhood folder to load, a letter and three digits such as `N004`; copied from the
    /// user's documents folder.
    #[arg(long)]
    pub(super) hood: String,
    /// The lot to load, by its name in the neighbourhood.
    #[arg(long)]
    pub(super) lot: Option<String>,
    /// The lot mode to switch to once the lot is loaded.
    #[arg(long, requires = "lot")]
    pub(super) mode: Option<Mode>,
    /// The game speed to set once the lot is loaded, in Live mode.
    #[arg(long, requires = "lot")]
    pub(super) speed: Option<Speed>,
    /// A cheat line for the scratch `userStartup.cheat`, run at startup; repeatable.
    #[arg(long = "startup-cheat")]
    pub(super) startup_cheats: Vec<String>,
    /// Copy the neighbourhood again even if the scratch folder has it.
    #[arg(long)]
    pub(super) fresh: bool,
    /// Play the intro movies.
    #[arg(long)]
    pub(super) intro: bool,
    /// Show the notice about packs without a sub-neighbourhood, which keeps the game paused until
    /// someone closes it.
    #[arg(long)]
    pub(super) notice: bool,
    /// The plugin to deploy (default: the i686 build next to this executable's target folder).
    #[arg(long)]
    pub(super) plugin: Option<PathBuf>,
    /// Seconds to wait for each step.
    #[arg(long, default_value_t = 300)]
    pub(super) timeout: u64,
    /// Record a load profile and write it here as JSON once the run is done: the game states with
    /// their times, and the game's file reads and sleeps (`docs/research/load-times.md`).
    #[arg(long)]
    pub(super) profile: Option<PathBuf>,
    /// With `--profile`, also time this game function: `<hex address>[=name]`; repeatable.
    #[arg(long = "profile-function", requires = "profile")]
    pub(super) profile_functions: Vec<String>,
    /// Nodes of execution history the plugin keeps per thread, for the stacks `plumb game errors`
    /// shows; 0 for none.
    #[arg(long, value_parser = clap::value_parser!(u32).range(0..=4096), default_value_t = DEFAULT_HISTORY)]
    pub(super) history: u32,
}

impl Run {
    pub(super) fn run(self, cx: &Context) -> Result<()> {
        ensure!(
            self.speed.is_none() || matches!(self.mode, None | Some(Mode::Live)),
            "--speed needs Live mode: Buy and Build mode keep the game paused"
        );
        let config = cx.config()?;
        let documents = config.user_dir.as_deref().context("user_dir isn't set in the config")?;
        let bin = launcher_dir(&config.game_dir)?;
        ensure!(
            running_pipes()?.is_empty(),
            "the game is already running; `plumb game stop` first"
        );

        let scratch = Scratch::new("game", &self.hood)?;
        cx.check_output(scratch.path())?;
        if let Some(path) = &self.profile {
            cx.check_output(path)?;
        }
        prepare_user_data(documents, &scratch, &self.hood, self.fresh)?;
        let profile = self.profile.clone();
        let mut launch = self.launch(scratch.path(), &bin)?;
        launch.spawn().with_context(|| format!("starting {LAUNCHER}"))?;
        eprintln!("started the game on {}", scratch.path().display());
        let mut client = self.drive()?;
        state::print_state(&mut client)?;
        if let Some(path) = profile {
            let report = client.request(json!({ "cmd": "profile" }))?;
            profile::print_phases(&report);
            std::fs::write(&path, serde_json::to_string_pretty(&report)?)
                .with_context(|| format!("writing {}", path.display()))?;
            eprintln!("wrote the profile to {}", path.display());
        }
        Ok(())
    }

    /// The startup cheats to write: the requested ones, with testing cheats first when a lot is to
    /// be loaded.
    fn startup_cheats(&self) -> Vec<String> {
        let mut startup_cheats = self.startup_cheats.clone();
        if self.lot.is_some() && !startup_cheats.iter().any(|c| c == TESTING_CHEATS) {
            startup_cheats.insert(0, TESTING_CHEATS.to_owned());
        }
        startup_cheats
    }

    /// The game's command line on a prepared scratch root, with the startup cheats written and the
    /// plugin deployed.
    pub(super) fn launch(&self, root: &Path, bin: &Path) -> Result<Process> {
        write_startup_cheats(root, &self.startup_cheats())?;
        let plugin = match &self.plugin {
            Some(path) => path.clone(),
            None => default_plugin()?,
        };
        deploy_plugin(&plugin, &bin.join("mods"))?;

        let mut launch = Process::new(bin.join(LAUNCHER));
        // The launcher lives as long as the game, so it must not keep this command's output open:
        // it gets null standard handles and inherits none of ours.
        crate::process::keep_std_handles_private();
        launch.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        self.configure(&mut launch, root, bin);
        Ok(launch)
    }

    /// The launcher's folder, arguments and environment.
    fn configure(&self, launch: &mut Process, root: &Path, bin: &Path) {
        launch.current_dir(bin).args([
            format!("-activeUserDataDir:{}\\", root.display()),
            "-propsNoSave".to_owned(),
            format!("-load:{}", self.hood),
        ]);
        // The control channel even when the plugin's settings file turns it off for play.
        launch.env("PLUMB_GAME_CONTROL", "1");
        launch.env("PLUMB_DEBUG_HISTORY", self.history.to_string());
        if !self.intro {
            launch.env("PLUMB_GAME_SKIP_INTRO", "1");
        }
        if !self.notice {
            launch.env("PLUMB_GAME_SKIP_NOTICE", "1");
        }
        if self.profile.is_some() {
            launch.env("PLUMB_GAME_PROFILE", "1");
        }
        if !self.profile_functions.is_empty() {
            launch.env("PLUMB_GAME_PROFILE_FUNCTIONS", self.profile_functions.join(","));
        }
    }

    /// Connects to the launched game and drives it to the requested lot, mode and speed.
    pub(super) fn drive(self) -> Result<Client> {
        let timeout = Duration::from_secs(self.timeout);
        let mut client = Client::connect(timeout)?;
        wait_for(&mut client, timeout, "the neighbourhood", |s| {
            state_id(s) == Some(STATE_NEIGHBORHOOD)
        })?;
        eprintln!("neighbourhood loaded");
        let Some(lot) = self.lot else { return Ok(client) };
        client.request(json!({ "cmd": "cheat", "line": format!("loadLot \"{lot}\"") }))?;
        wait_for(&mut client, timeout, "the lot", on_lot)?;
        eprintln!("lot loaded");
        if let Some(mode) = self.mode {
            control::switch_mode(&mut client, mode, timeout)?;
        }
        if let Some(speed) = self.speed {
            control::set_speed(&mut client, speed, timeout)?;
        }
        Ok(client)
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use clap::Parser;

    use super::*;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        run: Run,
    }

    fn parse(args: &[&str]) -> Run {
        Cli::try_parse_from(std::iter::once("run").chain(args.iter().copied()))
            .unwrap()
            .run
    }

    #[test]
    fn loading_a_lot_turns_testing_cheats_on_once() {
        assert!(parse(&["--hood", "N001"]).startup_cheats().is_empty());
        assert_eq!(
            parse(&["--hood", "N001", "--lot", "Home", "--startup-cheat", "aging off"]).startup_cheats(),
            [TESTING_CHEATS, "aging off"]
        );
        assert_eq!(
            parse(&["--hood", "N001", "--lot", "Home", "--startup-cheat", TESTING_CHEATS]).startup_cheats(),
            [TESTING_CHEATS]
        );
    }

    #[test]
    fn the_launcher_runs_on_the_scratch_root() {
        let run = parse(&[
            "--hood",
            "N004",
            "--intro",
            "--profile",
            "p.json",
            "--profile-function",
            "0x401000=main",
        ]);
        let mut launch = Process::new("Sims2RPC.exe");
        run.configure(&mut launch, Path::new(r"C:\scratch\game\N004"), Path::new(r"C:\TSBin"));
        let args: Vec<_> = launch.get_args().collect();
        assert_eq!(
            args,
            [
                r"-activeUserDataDir:C:\scratch\game\N004\",
                "-propsNoSave",
                "-load:N004"
            ]
            .map(OsStr::new)
        );
        assert_eq!(launch.get_current_dir(), Some(Path::new(r"C:\TSBin")));
        let envs: Vec<_> = launch.get_envs().collect();
        let env = |name: &str| envs.iter().find(|(k, _)| *k == name).and_then(|(_, v)| *v);
        assert_eq!(env("PLUMB_GAME_CONTROL"), Some(OsStr::new("1")));
        assert_eq!(env("PLUMB_GAME_SKIP_INTRO"), None);
        assert_eq!(env("PLUMB_GAME_SKIP_NOTICE"), Some(OsStr::new("1")));
        assert_eq!(env("PLUMB_GAME_PROFILE"), Some(OsStr::new("1")));
        assert_eq!(env("PLUMB_GAME_PROFILE_FUNCTIONS"), Some(OsStr::new("0x401000=main")));
    }

    #[test]
    fn a_run_keeps_history_unless_told_otherwise() {
        let history = |args: &[&str]| {
            let mut launch = Process::new("Sims2RPC.exe");
            parse(args).configure(&mut launch, Path::new(r"C:\scratch\game\N004"), Path::new(r"C:\TSBin"));
            launch
                .get_envs()
                .find(|(k, _)| *k == "PLUMB_DEBUG_HISTORY")
                .and_then(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
        };
        assert_eq!(history(&["--hood", "N004"]).as_deref(), Some("256"));
        assert_eq!(history(&["--hood", "N004", "--history", "64"]).as_deref(), Some("64"));
        assert_eq!(history(&["--hood", "N004", "--history", "0"]).as_deref(), Some("0"));
        let cli = |args: &[&str]| Cli::try_parse_from(std::iter::once("run").chain(args.iter().copied()));
        assert!(cli(&["--hood", "N004", "--history", "4097"]).is_err());
    }

    #[test]
    fn mode_and_speed_need_a_lot() {
        let cli = |args: &[&str]| Cli::try_parse_from(std::iter::once("run").chain(args.iter().copied()));
        assert!(cli(&["--hood", "N001", "--mode", "buy"]).is_err());
        assert!(cli(&["--hood", "N001", "--speed", "3"]).is_err());
        assert!(cli(&["--hood", "N001", "--lot", "Home", "--speed", "pause"]).is_ok());
    }
}

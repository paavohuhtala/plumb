//! `plumb game test`: run an in-game test suite on a fresh scratch copy of a neighbourhood in a
//! session that tears down however the run ends (`docs/in-game-tests.md`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use clap::Args;
use plumb_api::{GameTestReport, GameTestResult, TestResultKind};

use super::install::{LAUNCHER, launcher_dir};
use super::results::{RunOptions, compare, describe, progress, result_of, run_suite};
use super::run::Run;
use super::session::{GameSession, Scratch, interrupted};
use super::suite::build_package;
use super::user_data::prepare_user_data;
use super::{Mode, Suite, differential, running_pipes};
use crate::context::Context;

#[derive(Args)]
pub struct Test {
    /// The suite folder: `suite.toml` and the test package's source tree in `source/`.
    suite: PathBuf,
    /// The neighbourhood folder to copy and load, a letter and three digits such as `N004`.
    #[arg(long, required_unless_present = "vm_only")]
    hood: Option<String>,
    /// The lot to run the tests on, by its name in the neighbourhood.
    #[arg(long, required_unless_present = "vm_only")]
    lot: Option<String>,
    /// Only tests whose name contains this text.
    #[arg(long)]
    filter: Option<String>,
    /// Keep the scratch folder and leave the game running.
    #[arg(long)]
    keep: bool,
    /// Start from the scratch folder a `--keep` run left, as it is, instead of a fresh copy.
    #[arg(long)]
    reuse: bool,
    /// The plugin to deploy (default: the i686 build next to this executable's target folder).
    #[arg(long)]
    plugin: Option<PathBuf>,
    /// Seconds to wait for each step of the launch, and at most for each timed test.
    #[arg(long, default_value_t = 300)]
    timeout: u64,
    /// Print the results as one JSON document on stdout; the progress lines go to stderr.
    #[arg(long)]
    json: bool,
    /// Also run each test in the interpreter and report where it differs from the game.
    #[arg(long)]
    vm: bool,
    /// Run the tests in the interpreter only, against the suite's expectations, without the game.
    #[arg(long, conflicts_with = "vm")]
    vm_only: bool,
}

/// What a game run of a suite gave: the results or why there are none, and what the teardown
/// found.
struct GameRun {
    tests: Result<Vec<GameTestResult>>,
    documents_changed: Option<Vec<String>>,
    teardown: Vec<String>,
}

impl Test {
    pub(super) fn run(self, cx: &Context) -> Result<()> {
        let suite = Suite::read(&self.suite)?;
        let package = build_package(&self.suite)?;
        if self.vm_only {
            return self.run_vm_only(&suite, package);
        }
        let vm = if self.vm {
            Some(differential::run_suite(
                package.clone(),
                &suite,
                self.filter.as_deref(),
            )?)
        } else {
            None
        };

        let GameRun {
            mut tests,
            documents_changed,
            teardown,
        } = self.run_game(cx, &suite, package);
        if interrupted() {
            tests = Err(anyhow::anyhow!("interrupted"));
        }
        if let (Some(vm), Ok(results)) = (vm, tests.as_mut()) {
            compare(results, vm, self.json);
        }
        if self.json {
            let report = GameTestReport {
                suite: suite.name.clone(),
                tests: tests.as_ref().ok().cloned(),
                error: tests.as_ref().err().map(|e| format!("{e:#}")),
                documents_changed: documents_changed.clone(),
                teardown: teardown.clone(),
                vm_only: false,
            };
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            for error in &teardown {
                eprintln!("teardown: {error}");
            }
        }
        if let Some(changed) = &documents_changed {
            ensure!(
                changed.is_empty(),
                "the documents folder changed: {}",
                changed.join(", ")
            );
        }
        ensure!(teardown.is_empty(), "the teardown failed: {}", teardown.join("; "));
        let failures = tests?.iter().filter(|r| !r.passed).count();
        ensure!(failures == 0, "{failures} of the suite's tests failed");
        Ok(())
    }

    /// Runs the suite in the game in a session, which tears down however the run ends.
    fn run_game(&self, cx: &Context, suite: &Suite, package: Vec<u8>) -> GameRun {
        let started = (|| {
            let hood = self.hood.clone().context("--hood is required")?;
            let config = cx.config()?;
            let documents = config.user_dir.clone().context("user_dir isn't set in the config")?;
            let bin = launcher_dir(&config.game_dir)?;
            ensure!(
                running_pipes()?.is_empty(),
                "the game is already running; `plumb game stop` first"
            );
            let scratch = Scratch::new("game-test", &hood)?;
            cx.check_output(scratch.path())?;
            let session = GameSession::new(scratch, &documents, self.keep)?;
            Ok((hood, documents, bin, session))
        })();
        let (hood, documents, bin, mut session) = match started {
            Ok(started) => started,
            Err(error) => {
                return GameRun {
                    tests: Err(error),
                    documents_changed: None,
                    teardown: Vec::new(),
                };
            }
        };
        let tests = self.run_in(&mut session, &documents, &hood, &bin, suite, package);
        let teardown = session.finish();
        GameRun {
            tests,
            documents_changed: teardown.documents_changed,
            teardown: teardown.errors,
        }
    }

    /// Prepares the session's scratch folder with the test package, launches the game into the
    /// lot and runs the suite.
    fn run_in(
        &self,
        session: &mut GameSession,
        documents: &Path,
        hood: &str,
        bin: &Path,
        suite: &Suite,
        package: Vec<u8>,
    ) -> Result<Vec<GameTestResult>> {
        let root = session.scratch().path().to_owned();
        prepare_user_data(documents, session.scratch(), hood, !self.reuse)?;
        let downloads = root.join("Downloads");
        std::fs::create_dir_all(&downloads)?;
        std::fs::write(downloads.join(format!("ts2test-{}.package", suite.name)), package)?;

        let run = Run {
            hood: hood.to_owned(),
            lot: self.lot.clone(),
            mode: Some(Mode::Live),
            speed: None,
            startup_cheats: Vec::new(),
            fresh: false,
            intro: false,
            notice: false,
            plugin: self.plugin.clone(),
            timeout: self.timeout,
            profile: None,
            profile_functions: Vec::new(),
            history: super::run::DEFAULT_HISTORY,
        };
        let options = RunOptions {
            filter: self.filter.as_deref(),
            wall: Duration::from_secs(self.timeout),
            json: self.json,
        };
        let mut launch = run.launch(&root, bin)?;
        session
            .spawn(&mut launch)
            .with_context(|| format!("starting {LAUNCHER}"))?;
        eprintln!("started the game on {}", root.display());
        let mut client = run.drive()?;
        run_suite(&mut client, suite, &options)
    }

    /// Runs the suite in the interpreter alone; a test passes when the interpreter's outcome
    /// meets the suite's expectation.
    fn run_vm_only(&self, suite: &Suite, package: Vec<u8>) -> Result<()> {
        let mut results = Vec::new();
        for (i, outcome) in differential::run_suite(package, suite, self.filter.as_deref())? {
            let result = result_of(&suite.tests[i], &outcome, None);
            progress(&describe(&result), self.json);
            results.push(result);
        }
        let failures = results
            .iter()
            .filter(|r| !r.passed && r.outcome.result != TestResultKind::Skipped)
            .count();
        if self.json {
            let report = GameTestReport {
                suite: suite.name.clone(),
                tests: Some(results),
                error: None,
                documents_changed: None,
                teardown: Vec::new(),
                vm_only: true,
            };
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        ensure!(
            failures == 0,
            "{failures} of the suite's tests failed in the interpreter"
        );
        Ok(())
    }
}

//! `plumb game`: start the game on a scratch copy of the user data and drive it through the
//! plugin's control channel (`docs/research/game-automation.md`, `docs/debugger.md#control-channel`).
//!
//! The user's documents folder is only read: every file the game writes goes to the scratch
//! folder, and the only file written to the install is the plugin in the loader's `mods` folder.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use clap::{Args, Subcommand, ValueEnum};
use plumb_core::install::find_uc_packs;
use serde_json::{Value, json};

use crate::context::Context;
use crate::paths;

mod differential;
mod harness;
mod session;

use session::{GameSession, Scratch, interrupted};

/// The plugin's file in the loader's folder.
const PLUGIN_FILE: &str = "plumb-debugger.asi";
/// Earlier builds of the plugin, removed when it is deployed.
const OLD_PLUGIN_FILES: [&str; 1] = ["plumb-live.asi"];
const LAUNCHER: &str = "Sims2RPC.exe";
const PIPE_DIR: &str = r"\\.\pipe\";
const PIPE_PREFIX: &str = "plumb-game-";

/// Game state IDs (`docs/research/game-automation.md#game-states`).
const STATE_NEIGHBORHOOD: u32 = 0xabea_28c7;
const STATE_LOT: u32 = 0x0bea_28c2;
/// Lot modes outside a lot: between screens, and the neighbourhood view.
const MODE_NONE: u32 = 0;
const MODE_NEIGHBORHOOD: u32 = 8;
/// `loadLot` is registered only with testing cheats on.
const TESTING_CHEATS: &str = "boolProp testingCheatsEnabled true";

/// Framework messages behind the lot UI's key bindings.
const MESSAGE_MODE: u32 = 0x6ca2_9aba;
const MESSAGE_PAUSE: u32 = 0x6ca2_9b13;
const MESSAGE_SPEED: u32 = 0x6ca2_9b2d;

#[derive(Subcommand)]
pub enum Command {
    /// Start the game on a scratch copy of a neighbourhood and drive it to a lot, mode and speed.
    Run(Run),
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
    Test(Test),
    /// Quit the running game without saving.
    Stop,
}

#[derive(Args)]
pub struct Run {
    /// The neighbourhood folder to load, a letter and three digits such as `N004`; copied from the
    /// user's documents folder.
    #[arg(long)]
    hood: String,
    /// The lot to load, by its name in the neighbourhood.
    #[arg(long)]
    lot: Option<String>,
    /// The lot mode to switch to once the lot is loaded.
    #[arg(long, requires = "lot")]
    mode: Option<Mode>,
    /// The game speed to set once the lot is loaded, in Live mode.
    #[arg(long, requires = "lot")]
    speed: Option<Speed>,
    /// A cheat line for the scratch `userStartup.cheat`, run at startup; repeatable.
    #[arg(long = "startup-cheat")]
    startup_cheats: Vec<String>,
    /// Copy the neighbourhood again even if the scratch folder has it.
    #[arg(long)]
    fresh: bool,
    /// Play the intro movies.
    #[arg(long)]
    intro: bool,
    /// Show the notice about packs without a sub-neighbourhood, which keeps the game paused until
    /// someone closes it.
    #[arg(long)]
    notice: bool,
    /// The plugin to deploy (default: the i686 build next to this executable's target folder).
    #[arg(long)]
    plugin: Option<PathBuf>,
    /// Seconds to wait for each step.
    #[arg(long, default_value_t = 300)]
    timeout: u64,
    /// Record a load profile and write it here as JSON once the run is done: the game states with
    /// their times, and the game's file reads and sleeps (`docs/research/load-times.md`).
    #[arg(long)]
    profile: Option<PathBuf>,
    /// With `--profile`, also time this game function: `<hex address>[=name]`; repeatable.
    #[arg(long = "profile-function", requires = "profile")]
    profile_functions: Vec<String>,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Mode {
    Live,
    Buy,
    Build,
}

impl Mode {
    /// The mode message's data, as the F1–F3 bindings send it.
    fn message_data(self) -> u32 {
        match self {
            Self::Live => 0,
            Self::Buy => 1,
            Self::Build => 2,
        }
    }

    /// The mode the lot mode manager reports.
    fn lot_mode(self) -> u32 {
        match self {
            Self::Live => 2,
            Self::Buy => 3,
            Self::Build => 4,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Speed {
    #[value(name = "1")]
    Normal,
    #[value(name = "2")]
    Fast,
    #[value(name = "3")]
    Ultra,
    Pause,
}

impl Command {
    pub fn run(self, cx: &Context) -> Result<()> {
        match self {
            Self::Run(run) => run.run(cx),
            Self::State => {
                println!("{}", Client::connect_running()?.request(json!({ "cmd": "state" }))?);
                Ok(())
            }
            Self::Cheat { line } => {
                Client::connect_running()?.request(json!({ "cmd": "cheat", "line": line }))?;
                Ok(())
            }
            Self::Mode { mode } => switch_mode(&mut Client::connect_running()?, mode, Duration::from_secs(60)),
            Self::Speed { speed } => {
                let mut client = Client::connect_running()?;
                let timeout = Duration::from_secs(60);
                if lot_mode(&client.request(json!({ "cmd": "state" }))?) != Some(Mode::Live.lot_mode()) {
                    switch_mode(&mut client, Mode::Live, timeout)?;
                }
                set_speed(&mut client, speed, timeout)
            }
            Self::Screenshot { out } => screenshot(cx, &out),
            Self::Test(test) => test.run(cx),
            Self::Stop => stop(Client::connect_running()?),
        }
    }
}

impl Run {
    fn run(self, cx: &Context) -> Result<()> {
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
        println!("{}", client.request(json!({ "cmd": "state" }))?);
        if let Some(path) = profile {
            let report = client.request(json!({ "cmd": "profile" }))?;
            print_phases(&report);
            std::fs::write(&path, serde_json::to_string_pretty(&report)?)
                .with_context(|| format!("writing {}", path.display()))?;
            eprintln!("wrote the profile to {}", path.display());
        }
        Ok(())
    }

    /// The game's command line on a prepared scratch root, with the startup cheats written and the
    /// plugin deployed.
    fn launch(&self, root: &Path, bin: &Path) -> Result<Process> {
        let mut startup_cheats = self.startup_cheats.clone();
        if self.lot.is_some() && !startup_cheats.iter().any(|c| c == TESTING_CHEATS) {
            startup_cheats.insert(0, TESTING_CHEATS.to_owned());
        }
        write_startup_cheats(root, &startup_cheats)?;
        let plugin = match &self.plugin {
            Some(path) => path.clone(),
            None => default_plugin()?,
        };
        deploy_plugin(&plugin, &bin.join("mods"))?;

        let mut launch = Process::new(bin.join(LAUNCHER));
        // The launcher lives as long as the game, so it must not keep this command's output open:
        // it gets null standard handles and inherits none of ours.
        keep_std_handles_private();
        launch.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        launch.current_dir(bin).args([
            format!("-activeUserDataDir:{}\\", root.display()),
            "-propsNoSave".to_owned(),
            format!("-load:{}", self.hood),
        ]);
        // The control channel even when the plugin's settings file turns it off for play.
        launch.env("PLUMB_GAME_CONTROL", "1");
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
        Ok(launch)
    }

    /// Connects to the launched game and drives it to the requested lot, mode and speed.
    fn drive(self) -> Result<Client> {
        let timeout = Duration::from_secs(self.timeout);
        let mut client = Client::connect(timeout)?;
        wait_for(&mut client, timeout, "the neighbourhood", |s| {
            state_id(s) == Some(STATE_NEIGHBORHOOD)
        })?;
        eprintln!("neighbourhood loaded");
        let Some(lot) = self.lot else { return Ok(client) };
        client.request(json!({ "cmd": "cheat", "line": format!("loadLot \"{lot}\"") }))?;
        wait_for(&mut client, timeout, "the lot", |s| {
            state_id(s) == Some(STATE_LOT)
                && lot_mode(s).is_some_and(|mode| mode != MODE_NONE && mode != MODE_NEIGHBORHOOD)
        })?;
        eprintln!("lot loaded");
        if let Some(mode) = self.mode {
            switch_mode(&mut client, mode, timeout)?;
        }
        if let Some(speed) = self.speed {
            set_speed(&mut client, speed, timeout)?;
        }
        Ok(client)
    }
}

/// Prints the profile's timeline: each change of game state and lot mode, with the time since the
/// process started and the main thread's CPU time and file reads since the previous change.
fn print_phases(report: &Value) {
    let Some(timeline) = report["timeline"].as_array() else {
        return;
    };
    let number = |v: &Value| v.as_u64().unwrap_or(0) as f64;
    let mut previous: Option<&Value> = None;
    println!(
        "{:>8} {:>8} {:>8} {:>9} {:>8} {:>6}  screen",
        "at s", "wall s", "main cpu", "read MB", "read s", "sys %"
    );
    // Entries recorded on other threads (the report, timer requests) have no main-thread CPU time.
    for entry in timeline.iter().filter(|e| e["main_cpu_us"].is_u64()) {
        let t = number(&entry["t_us"]) / 1e6;
        let system = previous.map_or(0.0, |p| {
            let busy = number(&entry["system_busy_us"]) - number(&p["system_busy_us"]);
            let total = number(&entry["system_total_us"]) - number(&p["system_total_us"]);
            if total > 0.0 { 100.0 * busy / total } else { 0.0 }
        });
        let (wall, cpu, mb, read) = match previous {
            Some(p) => (
                t - number(&p["t_us"]) / 1e6,
                (number(&entry["main_cpu_us"]) - number(&p["main_cpu_us"])) / 1e6,
                (number(&entry["counters"]["main"]["read_bytes"]) + number(&entry["counters"]["other"]["read_bytes"])
                    - number(&p["counters"]["main"]["read_bytes"])
                    - number(&p["counters"]["other"]["read_bytes"]))
                    / 1e6,
                (number(&entry["counters"]["main"]["read_ns"]) - number(&p["counters"]["main"]["read_ns"])) / 1e9,
            ),
            None => (t, number(&entry["main_cpu_us"]) / 1e6, 0.0, 0.0),
        };
        let screen = match (entry["state"].as_u64(), entry["lot_mode"].as_u64()) {
            (Some(state), Some(mode)) => format!("{state:#010x} mode {mode}"),
            (Some(state), None) => format!("{state:#010x}"),
            _ => entry["event"].as_str().unwrap_or("").to_owned(),
        };
        println!("{t:>8.2} {wall:>8.2} {cpu:>8.2} {mb:>9.1} {read:>8.2} {system:>6.0}  {screen}");
        previous = Some(entry);
    }
}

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

/// `suite.toml`.
#[derive(serde::Deserialize)]
struct Suite {
    /// A plain name (letters, digits, `-` and `_`), which names the test package.
    name: String,
    #[serde(rename = "test")]
    tests: Vec<SuiteTest>,
}

#[derive(serde::Deserialize)]
struct SuiteTest {
    tree: u16,
    name: String,
    #[serde(default)]
    expect: Expect,
    /// Run on the first object with this definition GUID instead of the lot's first object.
    guid: Option<u32>,
    /// Run on the harness's test controller, an object of its own created out of the world.
    #[serde(default)]
    controller: bool,
    /// A timed test: pushed onto the object's thread and run with the clock, failing when it hasn't
    /// returned after this many game minutes.
    minutes: Option<u32>,
    #[serde(default)]
    args: Vec<u16>,
}

/// What a test's tree must do: exit true or false, or raise a VM error.
#[derive(serde::Deserialize, Default)]
#[serde(untagged)]
enum Expect {
    #[default]
    #[serde(skip)]
    True,
    Exit(String),
    Error {
        error: i64,
    },
}

impl Expect {
    fn matches(&self, outcome: &Value) -> bool {
        match self {
            Self::True => outcome["result"] == "true",
            Self::Exit(exit) => outcome["result"] == exit.as_str(),
            Self::Error { error } => outcome["result"] == "error" && outcome["error"]["code"] == *error,
        }
    }
}

type Snapshot = std::collections::BTreeMap<PathBuf, (u64, std::time::SystemTime)>;

impl Test {
    fn run(self, cx: &Context) -> Result<()> {
        let suite: Suite =
            toml::from_str(&std::fs::read_to_string(self.suite.join("suite.toml"))?).context("reading suite.toml")?;
        ensure!(
            paths::is_slug(&suite.name),
            "the suite's name {:?} must be letters, digits, - and _",
            suite.name
        );
        for test in &suite.tests {
            if let Expect::Exit(exit) = &test.expect {
                ensure!(
                    exit == "true" || exit == "false" || (exit == "timeout" && test.minutes.is_some()),
                    "{}: expect is true, false, timeout (for a timed test) or {{ error = <code> }}",
                    test.name
                );
            }
        }
        let mut tree = plumb_source::SourceTree::read(&self.suite.join("source"))?;
        harness::add_to(&mut tree);
        let manifest = plumb_source::Manifest::of(&tree)?;
        ensure!(
            manifest.names == plumb_source::Names::Package && !manifest.omit_unchanged,
            "a test package's source tree must use names = \"package\""
        );
        let (writer, _) = plumb_source::build(&tree, None)?;
        let package = writer.write()?;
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
            let report = json!({
                "suite": suite.name,
                "tests": tests.as_ref().ok(),
                "error": tests.as_ref().err().map(|e| format!("{e:#}")),
                "documents_changed": documents_changed,
                "teardown": teardown,
            });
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
    ) -> Result<Vec<TestResult>> {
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
}

/// What a game run of a suite gave: the results or why there are none, and what the teardown
/// found.
struct GameRun {
    tests: Result<Vec<TestResult>>,
    documents_changed: Option<Vec<String>>,
    teardown: Vec<String>,
}

impl Test {
    /// Runs the suite in the interpreter alone; a test passes when the interpreter's outcome
    /// meets the suite's expectation.
    fn run_vm_only(&self, suite: &Suite, package: Vec<u8>) -> Result<()> {
        let mut results = Vec::new();
        for (i, outcome) in differential::run_suite(package, suite, self.filter.as_deref())? {
            let result = result_of(&suite.tests[i], &outcome, None);
            let line = describe(&result);
            if self.json {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
            results.push(result);
        }
        if self.json {
            let report = json!({ "suite": suite.name, "tests": results, "error": null, "vm_only": true });
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        let failures = results.iter().filter(|r| !r.passed && r.result != "skipped").count();
        ensure!(
            failures == 0,
            "{failures} of the suite's tests failed in the interpreter"
        );
        Ok(())
    }
}

/// Attaches the interpreter's outcome to each game result and prints the tests where they differ.
fn compare(results: &mut [TestResult], vm: Vec<(usize, Value)>, json: bool) {
    let mut differ = 0;
    for (result, (_, outcome)) in results.iter_mut().zip(vm) {
        let game = json!({
            "result": result.result,
            "reports": result.reports,
            "error": result.error,
        });
        if outcome["result"] != "skipped" {
            result.vm_difference = differential::difference(&game, &outcome);
        }
        if let Some(d) = &result.vm_difference {
            differ += 1;
            let line = format!("VM differs 0x{:04X} {}: {d}", result.tree, result.name);
            if json {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        }
        result.vm = Some(outcome);
    }
    let line = format!("{differ} of {} tests differ in the interpreter", results.len());
    if json {
        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

struct RunOptions<'a> {
    filter: Option<&'a str>,
    /// The longest a timed test may take in real time.
    wall: Duration,
    json: bool,
}

/// One test's result, as `--json` prints it.
#[derive(serde::Serialize)]
struct TestResult {
    tree: u16,
    name: String,
    passed: bool,
    /// `true`, `false`, `error`, `timeout`, or `failed` when the harness couldn't run it.
    result: String,
    me: Option<u64>,
    reports: Value,
    error: Value,
    /// Game minutes a timed test ran.
    minutes: Option<i64>,
    /// Why the harness couldn't run the test.
    message: Option<String>,
    /// With `--vm`, the interpreter's outcome, and how it differs from the game's.
    #[serde(skip_serializing_if = "Option::is_none")]
    vm: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vm_difference: Option<String>,
}

/// Runs each test and prints a line for it.
fn run_suite(client: &mut Client, suite: &Suite, options: &RunOptions) -> Result<Vec<TestResult>> {
    let mut results = Vec::new();
    let mut controller = None;
    let mut clock = harness::Clock::new(Duration::from_secs(60));
    for test in &suite.tests {
        if options.filter.is_some_and(|f| !test.name.contains(f)) {
            continue;
        }
        let result = run_one(client, test, options, &mut controller, &mut clock).unwrap_or_else(|error| TestResult {
            tree: test.tree,
            name: test.name.clone(),
            passed: false,
            result: "failed".into(),
            me: None,
            reports: Value::Null,
            error: Value::Null,
            minutes: None,
            message: Some(format!("{error:#}")),
            vm: None,
            vm_difference: None,
        });
        let line = describe(&result);
        if options.json {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
        results.push(result);
    }
    clock.pause(client)?;
    Ok(results)
}

fn run_one(
    client: &mut Client,
    test: &SuiteTest,
    options: &RunOptions,
    controller: &mut Option<u16>,
    clock: &mut harness::Clock,
) -> Result<TestResult> {
    let mut request = json!({ "cmd": "run_test", "tree": test.tree, "args": test.args });
    if test.controller {
        request["me"] = json!(harness::controller(client, controller)?);
    } else if let Some(guid) = test.guid {
        request["guid"] = json!(guid);
    }
    let (mut outcome, minutes) = match test.minutes {
        Some(limit) => {
            let (outcome, minutes) = harness::run_timed(client, clock, request, limit, options.wall)?;
            (outcome, Some(minutes))
        }
        None => (client.request(request)?, None),
    };
    if outcome["result"] == "aborted" {
        outcome["result"] = json!("timeout");
    }
    Ok(result_of(test, &outcome, minutes))
}

/// A test's result from the outcome the plugin (or the interpreter) gave.
fn result_of(test: &SuiteTest, outcome: &Value, minutes: Option<i64>) -> TestResult {
    let checks_pass = outcome["reports"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|r| r["actual"] == r["expected"]);
    TestResult {
        tree: test.tree,
        name: test.name.clone(),
        passed: test.expect.matches(outcome) && checks_pass,
        result: outcome["result"].as_str().unwrap_or("?").to_owned(),
        me: outcome["me"].as_u64(),
        reports: outcome["reports"].clone(),
        error: outcome["error"].clone(),
        minutes,
        message: outcome["message"].as_str().map(str::to_owned),
        vm: None,
        vm_difference: None,
    }
}

/// A result's line: pass or FAIL, the tree, the name, what it did and the failed checks.
fn describe(result: &TestResult) -> String {
    let got = match result.result.as_str() {
        "error" => format!(
            "error {} at tree 0x{:04X} node {}",
            result.error["code"],
            result.error["tree"].as_u64().unwrap_or(0),
            result.error["node"]
        ),
        "timeout" => format!("timed out after {} game minutes", result.minutes.unwrap_or(0)),
        "failed" => format!("couldn't run: {}", result.message.as_deref().unwrap_or("")),
        "unmodelled" => format!("unmodelled: {}", result.message.as_deref().unwrap_or("")),
        "skipped" => format!("skipped: {}", result.message.as_deref().unwrap_or("")),
        other => match result.minutes {
            Some(minutes) => format!("{other} after {minutes} game minutes"),
            None => other.to_owned(),
        },
    };
    let reports = result.reports.as_array().map_or(&[][..], Vec::as_slice);
    let bad: Vec<String> = reports
        .iter()
        .filter(|r| r["actual"] != r["expected"])
        .map(|r| format!("check {}: {} (expected {})", r["check"], r["actual"], r["expected"]))
        .collect();
    format!(
        "{} 0x{:04X} {} ({got}, {} checks{}{})",
        match (result.passed, result.result.as_str()) {
            (_, "skipped") => "skip",
            (true, _) => "pass",
            (false, _) => "FAIL",
        },
        result.tree,
        result.name,
        reports.len(),
        if bad.is_empty() { "" } else { "; " },
        bad.join("; ")
    )
}

/// Every file under the documents folder with its size and modification time.
fn snapshot(documents: &Path) -> Result<Snapshot> {
    let mut files = Snapshot::new();
    for entry in walkdir::WalkDir::new(documents) {
        let entry = entry?;
        if entry.file_type().is_file() {
            let metadata = entry.metadata()?;
            files.insert(entry.path().to_owned(), (metadata.len(), metadata.modified()?));
        }
    }
    Ok(files)
}

fn changes(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut changed: Vec<String> = after
        .iter()
        .filter(|(path, stamp)| before.get(*path) != Some(stamp))
        .map(|(path, _)| path.display().to_string())
        .collect();
    changed.extend(
        before
            .keys()
            .filter(|path| !after.contains_key(*path))
            .map(|path| format!("{} (removed)", path.display())),
    );
    changed
}

/// How long to wait for a posted message to take effect before posting it again: the lot's UI
/// ignores mode messages until it has finished setting up, a few seconds after the lot loads.
const REPOST_INTERVAL: Duration = Duration::from_secs(5);

fn switch_mode(client: &mut Client, mode: Mode, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    let in_mode = |s: &Value| lot_mode(s) == Some(mode.lot_mode());
    loop {
        client.request(json!({ "cmd": "post", "type": MESSAGE_MODE, "data1": mode.message_data() }))?;
        let wait = REPOST_INTERVAL.min(deadline.saturating_duration_since(Instant::now()));
        if wait_for(client, wait, "the mode switch", in_mode).is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            bail!("timed out waiting for the mode switch");
        }
    }
    eprintln!(
        "in {} mode",
        mode.to_possible_value()
            .map(|v| v.get_name().to_owned())
            .unwrap_or_default()
    );
    Ok(())
}

/// Sets the speed or pauses through the UI's messages, as the 1–3 and P keys do, and waits for the
/// clock to report it. A speed message also unpauses.
fn set_speed(client: &mut Client, speed: Speed, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    let (message, target) = match speed {
        Speed::Pause => (json!({ "cmd": "post", "type": MESSAGE_PAUSE }), None),
        Speed::Normal => (json!({ "cmd": "post", "type": MESSAGE_SPEED, "data1": 0 }), Some(1)),
        Speed::Fast => (json!({ "cmd": "post", "type": MESSAGE_SPEED, "data1": 1 }), Some(2)),
        Speed::Ultra => (json!({ "cmd": "post", "type": MESSAGE_SPEED, "data1": 2 }), Some(3)),
    };
    let done = move |s: &Value| match target {
        None => s["paused"].as_bool() == Some(true),
        Some(speed) => s["paused"].as_bool() == Some(false) && s["speed"].as_u64() == Some(speed),
    };
    loop {
        if done(&client.request(json!({ "cmd": "state" }))?) {
            break;
        }
        // The pause message toggles, so post it only while the game runs.
        client.request(message.clone())?;
        let wait = REPOST_INTERVAL.min(deadline.saturating_duration_since(Instant::now()));
        if wait_for(client, wait, "the speed change", done).is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            bail!("timed out waiting for the speed change; a dialog may be holding the game paused");
        }
    }
    let state = client.request(json!({ "cmd": "state" }))?;
    match state["speed"].as_u64() {
        Some(speed) if state["paused"].as_bool() == Some(false) => eprintln!("running at speed {speed}"),
        _ => eprintln!("paused"),
    }
    Ok(())
}

fn screenshot(cx: &Context, out: &Path) -> Result<()> {
    let out = std::path::absolute(out)?;
    cx.check_output(&out)?;
    // The plugin writes only into its capture folder; the file is moved from there.
    let name = out.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let reply = Client::connect_running()?.request(json!({ "cmd": "screenshot", "name": name }))?;
    let captured = PathBuf::from(
        reply["path"]
            .as_str()
            .context("the plugin didn't say where it wrote the file")?,
    );
    std::fs::copy(&captured, &out).with_context(|| format!("copying {} to {}", captured.display(), out.display()))?;
    let _ = std::fs::remove_file(&captured);
    println!("{}x{} {}", reply["width"], reply["height"], out.display());
    Ok(())
}

/// Stops child processes from inheriting this process's standard handles, which a spawned
/// process otherwise gets along with every other inheritable handle.
fn keep_std_handles_private() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            unsafe { SetHandleInformation(GetStdHandle(id), HANDLE_FLAG_INHERIT, 0) };
        }
    }
}

fn stop(mut client: Client) -> Result<()> {
    let process = client.request(json!({ "cmd": "ping" }))?["process"]
        .as_u64()
        .context("no process ID")?;
    let _ = client.request(json!({ "cmd": "cheat", "line": "quit" }));
    drop(client);
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if running_pipes()?.is_empty() {
            eprintln!("the game quit");
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Process::new("taskkill")
        .args(["/PID", &process.to_string(), "/F"])
        .status()?;
    eprintln!("the game didn't quit; ended process {process}");
    Ok(())
}

fn state_id(state: &Value) -> Option<u32> {
    state["state"].as_u64().map(|v| v as u32)
}

fn lot_mode(state: &Value) -> Option<u32> {
    state["lot_mode"].as_u64().map(|v| v as u32)
}

fn wait_for(client: &mut Client, timeout: Duration, what: &str, done: impl Fn(&Value) -> bool) -> Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        // While the game loads, its main thread can be busy for longer than a request waits.
        let state = match client.request(json!({ "cmd": "state" })) {
            Ok(state) => state,
            Err(error) if Instant::now() <= deadline && !interrupted() => {
                eprintln!("waiting for {what}: {error}");
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            Err(error) => return Err(error),
        };
        if done(&state) {
            return Ok(());
        }
        if Instant::now() > deadline {
            bail!("timed out waiting for {what}; last state {state}");
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The newest pack's `TSBin`, where Sims2RPC and its `mods` folder live.
fn launcher_dir(game_dir: &Path) -> Result<PathBuf> {
    find_uc_packs(game_dir)
        .into_iter()
        .rev()
        .filter_map(|pack| pack.data_dir.parent().map(|p| p.join("TSBin")))
        .find(|bin| bin.join(LAUNCHER).is_file())
        .with_context(|| format!("no TSBin with {LAUNCHER} under {}", game_dir.display()))
}

/// The scratch user data root: the neighbourhood, the neighbourhood manager, the user's settings
/// and the accessory cache, copied from the documents folder, which is only read.
fn prepare_user_data(documents: &Path, scratch: &Scratch, hood: &str, fresh: bool) -> Result<()> {
    let root = scratch.path();
    let target = root.join("Neighborhoods").join(hood);
    if target.is_dir() && !fresh {
        return Ok(());
    }
    let source = documents.join("Neighborhoods").join(hood);
    ensure!(source.is_dir(), "no neighbourhood {}", source.display());
    scratch.clear()?;
    copy_tree(&source, &target)?;
    copy_file(
        &documents.join("Neighborhoods/NeighborhoodManager.package"),
        &root.join("Neighborhoods"),
    )?;
    copy_file(&documents.join("Config/userProps.xml"), &root.join("Config"))?;
    let accessory = documents.join("Accessory.cache");
    if accessory.is_file() {
        copy_file(&accessory, root)?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(from) {
        let entry = entry?;
        let target = to.join(entry.path().strip_prefix(from)?);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            std::fs::copy(entry.path(), &target).with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn copy_file(file: &Path, folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let name = file.file_name().context("no file name")?;
    std::fs::copy(file, folder.join(name)).with_context(|| format!("copying {}", file.display()))?;
    Ok(())
}

/// `Config/userStartup.cheat` under the scratch root, which the game runs at startup.
fn write_startup_cheats(root: &Path, cheats: &[String]) -> Result<()> {
    let config = root.join("Config");
    std::fs::create_dir_all(&config)?;
    let mut text = cheats.join("\r\n");
    text.push_str("\r\n");
    std::fs::write(config.join("userStartup.cheat"), text)?;
    Ok(())
}

/// The i686 plugin build in the target folder this executable was built into.
fn default_plugin() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let profile_dir = exe.parent().context("no executable folder")?;
    let target = profile_dir.parent().context("no target folder")?;
    ["release", "debug"]
        .iter()
        .map(|profile| {
            target
                .join("i686-pc-windows-msvc")
                .join(profile)
                .join("plumb_debugger.dll")
        })
        .find(|path| path.is_file())
        .context("no plugin build; run `cargo build -p plumb-debugger --target i686-pc-windows-msvc --release`")
}

/// Copies the plugin into the loader's folder, replacing earlier builds of it.
fn deploy_plugin(plugin: &Path, mods: &Path) -> Result<()> {
    ensure!(mods.is_dir(), "no loader folder {}", mods.display());
    for old in OLD_PLUGIN_FILES {
        let path = mods.join(old);
        if path.is_file() {
            std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    let target = mods.join(PLUGIN_FILE);
    std::fs::copy(plugin, &target).with_context(|| format!("copying the plugin to {}", target.display()))?;
    Ok(())
}

/// The control pipes of running games.
fn running_pipes() -> Result<Vec<String>> {
    Ok(std::fs::read_dir(PIPE_DIR)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with(PIPE_PREFIX))
        .collect())
}

/// A connection to the plugin's control channel.
struct Client {
    reader: BufReader<File>,
    writer: File,
}

impl Client {
    /// Waits for a game's control pipe to appear and connects to it.
    fn connect(timeout: Duration) -> Result<Self> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(name) = running_pipes()?.into_iter().next()
                && let Ok(client) = Self::open(&name)
            {
                return Ok(client);
            }
            ensure!(!interrupted(), "interrupted");
            if Instant::now() > deadline {
                bail!("the game's plugin didn't open its control channel; see mods/plumb-debugger.log");
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn connect_running() -> Result<Self> {
        let name = running_pipes()?
            .into_iter()
            .next()
            .context("the game isn't running with the plugin")?;
        Self::open(&name)
    }

    fn open(name: &str) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!("{PIPE_DIR}{name}"))?;
        Ok(Self {
            reader: BufReader::new(file.try_clone()?),
            writer: file,
        })
    }

    /// Sends one request and returns the reply, or the plugin's error.
    fn request(&mut self, request: Value) -> Result<Value> {
        ensure!(!interrupted(), "interrupted");
        let mut line = request.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        let mut reply = String::new();
        ensure!(
            self.reader.read_line(&mut reply)? > 0,
            "the game closed the control channel"
        );
        let reply: Value = serde_json::from_str(&reply)?;
        if reply["ok"] != Value::Bool(true) {
            bail!("the game refused {request}: {}", reply["error"]);
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use plumb_core::{Package, ResourceKey, TypeId};

    use super::*;

    const GLOBAL_GROUP: u32 = 0x7FD4_6CD0;

    /// Every in-repo suite parses, builds without the game, and holds each test's tree and the
    /// report tree in the unused global range.
    #[test]
    fn in_repo_suites_build() {
        let suites = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/in-game");
        let mut count = 0;
        for entry in std::fs::read_dir(&suites).unwrap() {
            let dir = entry.unwrap().path();
            let suite: Suite = toml::from_str(&std::fs::read_to_string(dir.join("suite.toml")).unwrap()).unwrap();
            let mut tree = plumb_source::SourceTree::read(&dir.join("source")).unwrap();
            harness::add_to(&mut tree);
            let (writer, _) = plumb_source::build(&tree, None).unwrap();
            let package = Package::parse(writer.write().unwrap()).unwrap();
            for instance in suite.tests.iter().map(|t| t.tree) {
                assert!(
                    (0x0F00..=0x0FFF).contains(&instance),
                    "{}: tree {instance:#x}",
                    suite.name
                );
                let key = ResourceKey::new(TypeId::BHAV, GLOBAL_GROUP, instance as u32, 0);
                assert!(package.find(&key).is_some(), "{}: no tree {instance:#x}", suite.name);
            }
            // Every test runs in the interpreter to an outcome, whatever it is.
            for (_, outcome) in differential::run_suite(writer.write().unwrap(), &suite, None).unwrap() {
                assert!(outcome["result"].is_string(), "{}: {outcome}", suite.name);
            }
            count += 1;
        }
        assert!(count > 0);
    }

    #[test]
    fn expectations_match_outcomes() {
        let error = json!({ "result": "error", "error": { "code": 38, "tree": 0x0F05, "node": 1 } });
        assert!(Expect::Error { error: 38 }.matches(&error));
        assert!(!Expect::True.matches(&error));
        assert!(Expect::Exit("false".into()).matches(&json!({ "result": "false" })));
        let suite: Suite = toml::from_str("name = \"x\"\n[[test]]\ntree = 0x0F00\nname = \"t\"\n").unwrap();
        assert!(matches!(suite.tests[0].expect, Expect::True));
    }
}

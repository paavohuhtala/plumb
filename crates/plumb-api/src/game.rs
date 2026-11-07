//! The running game: what `plumb game state` prints, and the report `plumb game test --json`
//! prints for an in-game test suite. Design: `docs/in-game-tests.md`, `docs/debugger.md`.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::UnknownValue;

/// What the game is doing, from the plugin's `state` reply.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameState {
    /// The game state ID (`0` before the state machine exists).
    pub state: u32,
    /// The last lot mode the game set since the plugin started watching.
    pub lot_mode: Option<u32>,
    pub paused: Option<bool>,
    /// The clock's speed: 1 normal, 2 fast, 3 ultra.
    pub speed: Option<u32>,
    pub intro_skipped: bool,
    pub notice_skipped: bool,
}

/// An in-game test suite's run.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameTestReport {
    pub suite: String,
    /// The tests run, in suite order; `None` when the run ended before it had results.
    pub tests: Option<Vec<GameTestResult>>,
    /// Why the run ended without results.
    pub error: Option<String>,
    /// The files added, changed or removed in the documents folder; `None` when it wasn't checked.
    pub documents_changed: Option<Vec<String>>,
    /// The teardown's errors: stopping the game, deleting the scratch folder, checking the
    /// documents folder.
    pub teardown: Vec<String>,
    /// The tests ran in the interpreter only, without the game.
    pub vm_only: bool,
}

/// One test's result.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameTestResult {
    /// The test tree's instance in the global group.
    pub tree: u16,
    pub name: String,
    /// The outcome meets the suite's expectation and every check holds.
    pub passed: bool,
    #[serde(flatten)]
    pub outcome: TestOutcome,
    /// The game minutes a timed test ran.
    pub minutes: Option<u32>,
    /// With `--vm`, the interpreter's outcome.
    pub vm: Option<TestOutcome>,
    /// With `--vm`, how the interpreter's outcome differs from the game's.
    pub vm_difference: Option<String>,
}

/// What a test's tree did, in the game or the interpreter.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TestOutcome {
    pub result: TestResultKind,
    /// The object the test ran on.
    pub me: Option<u32>,
    /// The checks the test reported, in order.
    #[serde(default)]
    pub reports: Vec<TestCheck>,
    pub error: Option<TestError>,
    /// Why the harness couldn't run the test, or what the interpreter doesn't model.
    pub message: Option<String>,
    /// Where the interpreter met what it doesn't model.
    pub at: Option<TestSite>,
}

impl TestOutcome {
    /// A test the harness couldn't run, and why.
    pub fn failed(message: String) -> Self {
        Self {
            result: TestResultKind::Failed,
            me: None,
            reports: Vec::new(),
            error: None,
            message: Some(message),
            at: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TestResultKind {
    /// The tree exited true.
    True,
    /// The tree exited false.
    False,
    /// The tree raised a VM error.
    Error,
    /// A timed test that ran out of game minutes or real time.
    Timeout,
    /// The harness couldn't run the test.
    Failed,
    /// The interpreter met an engine primitive it doesn't model.
    Unmodelled,
    /// The interpreter can't run the test: a timed test needs the clock.
    Skipped,
}

names!(TestResultKind "test result" {
    True => "true",
    False => "false",
    Error => "error",
    Timeout => "timeout",
    Failed => "failed",
    Unmodelled => "unmodelled",
    Skipped => "skipped",
});

/// A check a test reported through the report tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TestCheck {
    pub check: i32,
    pub actual: i32,
    pub expected: i32,
}

/// A VM error a test raised, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TestError {
    pub code: i32,
    pub tree: Option<u16>,
    pub node: Option<u16>,
}

/// A node of a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TestSite {
    pub tree: u16,
    pub node: u16,
}

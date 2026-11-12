//! An in-game test suite's folder: `suite.toml` and the test package's source tree in `source/`
//! (`docs/in-game-tests.md`).

use std::path::Path;

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use plumb_debugger_protocol::{ErrorSnapshot, StepOutcome};
use serde_json::Value;

use super::harness;
use crate::paths;

/// `suite.toml`.
#[derive(serde::Deserialize)]
pub(super) struct Suite {
    /// A plain name (letters, digits, `-` and `_`), which names the test package.
    pub name: String,
    #[serde(rename = "test")]
    pub tests: Vec<SuiteTest>,
}

#[derive(serde::Deserialize)]
pub(super) struct SuiteTest {
    pub tree: u16,
    pub name: String,
    #[serde(default)]
    pub expect: Expect,
    /// Run on the first object with this definition GUID instead of the lot's first object.
    pub guid: Option<u32>,
    /// Run on the harness's test controller, an object of its own created out of the world.
    #[serde(default)]
    pub controller: bool,
    /// A timed test: pushed onto the object's thread and run with the clock, failing when it hasn't
    /// returned after this many game minutes.
    pub minutes: Option<u32>,
    #[serde(default)]
    pub args: Vec<u16>,
    /// What the plugin must have kept of the first VM error the test raises.
    pub snapshot: Option<SnapshotSpec>,
}

/// What a test expects of the error snapshot the debugger plugin keeps.
#[derive(serde::Deserialize, Debug, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct SnapshotSpec {
    /// The top frames of the stack, top first. A stack with more frames matches.
    #[serde(default)]
    pub frames: Vec<FrameSpec>,
    /// Temps by index, 0 to 7.
    #[serde(default)]
    pub temps: BTreeMap<String, i32>,
    /// The last nodes the thread ran, oldest first. Longer history matches.
    #[serde(default)]
    pub history_tail: Vec<StepSpec>,
}

#[derive(serde::Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct FrameSpec {
    pub tree: u16,
    pub node: u16,
    pub params: Option<Vec<i32>>,
    pub locals: Option<Vec<i32>>,
}

/// A step in `history_tail`: `[tree, node]`, `[tree, node, outcome]` or
/// `[tree, node, outcome, result]`.
#[derive(serde::Deserialize, Debug)]
#[serde(untagged)]
pub(super) enum StepSpec {
    Node(u16, u16),
    Outcome(u16, u16, String),
    Result(u16, u16, String, bool),
}

impl StepSpec {
    fn parts(&self) -> (u16, u16, Option<&str>, Option<bool>) {
        match self {
            Self::Node(tree, node) => (*tree, *node, None, None),
            Self::Outcome(tree, node, outcome) => (*tree, *node, Some(outcome), None),
            Self::Result(tree, node, outcome, result) => (*tree, *node, Some(outcome), Some(*result)),
        }
    }
}

fn outcome_name(outcome: StepOutcome) -> &'static str {
    match outcome {
        StepOutcome::Done => "done",
        StepOutcome::Yielded => "yielded",
        StepOutcome::Invalid => "invalid",
        StepOutcome::Error => "error",
    }
}

/// Values as the game stores them: 16 bits.
fn words(values: &[i32]) -> Vec<u16> {
    values.iter().map(|&v| v as u16).collect()
}

impl SnapshotSpec {
    /// Whether `error` has the stack, temps and history this expects, or the first thing that
    /// differs.
    pub fn check(&self, error: &ErrorSnapshot) -> std::result::Result<(), String> {
        if error.frames.len() < self.frames.len() {
            return Err(format!(
                "the stack has {} frames, expected at least {}",
                error.frames.len(),
                self.frames.len()
            ));
        }
        for (i, (want, got)) in self.frames.iter().zip(&error.frames).enumerate() {
            if (want.tree, want.node) != (got.tree, got.node) {
                return Err(format!(
                    "frame {i} is at tree {:#06x} node {}, expected tree {:#06x} node {}",
                    got.tree, got.node, want.tree, want.node
                ));
            }
            for (what, want, got) in [
                ("params", &want.params, &got.params),
                ("locals", &want.locals, &got.locals),
            ] {
                if let Some(want) = want
                    && words(want) != *got
                {
                    return Err(format!("frame {i} {what} are {got:?}, expected {:?}", words(want)));
                }
            }
        }
        for (index, want) in &self.temps {
            let at: usize = index
                .parse()
                .ok()
                .filter(|&i| i < 8)
                .ok_or_else(|| format!("temps.{index}: expected an index from 0 to 7"))?;
            if error.temps[at] != *want as u16 {
                return Err(format!("temp {at} is {}, expected {}", error.temps[at], *want as u16));
            }
        }
        let want = &self.history_tail;
        if error.history.len() < want.len() {
            return Err(format!(
                "the history has {} steps, expected at least {}",
                error.history.len(),
                want.len()
            ));
        }
        let tail = &error.history[error.history.len() - want.len()..];
        for (i, (want, got)) in want.iter().zip(tail).enumerate() {
            let (tree, node, outcome, result) = want.parts();
            let same = (tree, node) == (got.tree, got.node)
                && outcome.is_none_or(|o| o == outcome_name(got.outcome))
                && result.is_none_or(|r| got.result == Some(r));
            if !same {
                return Err(format!(
                    "history step {i} from the end of the expected tail is tree {:#06x} node {} {} result {:?}, expected tree {tree:#06x} node {node}{}{}",
                    got.tree,
                    got.node,
                    outcome_name(got.outcome),
                    got.result,
                    outcome.map(|o| format!(" {o}")).unwrap_or_default(),
                    result.map(|r| format!(" result {r}")).unwrap_or_default(),
                ));
            }
        }
        Ok(())
    }
}

/// What a test's tree must do: exit true or false, or raise a VM error.
#[derive(serde::Deserialize, Default)]
#[serde(untagged)]
pub(super) enum Expect {
    #[default]
    #[serde(skip)]
    True,
    Exit(String),
    Error {
        error: i64,
    },
}

impl Expect {
    pub fn matches(&self, outcome: &Value) -> bool {
        match self {
            Self::True => outcome["result"] == "true",
            Self::Exit(exit) => outcome["result"] == exit.as_str(),
            Self::Error { error } => outcome["result"] == "error" && outcome["error"]["code"] == *error,
        }
    }
}

impl Suite {
    /// Reads and checks a suite folder's `suite.toml`.
    pub fn read(dir: &Path) -> Result<Self> {
        let suite: Self =
            toml::from_str(&std::fs::read_to_string(dir.join("suite.toml"))?).context("reading suite.toml")?;
        suite.check()?;
        Ok(suite)
    }

    /// The name is a plain name, and every expectation is one the test can meet.
    fn check(&self) -> Result<()> {
        ensure!(
            paths::is_slug(&self.name),
            "the suite's name {:?} must be letters, digits, - and _",
            self.name
        );
        for test in &self.tests {
            if let Some(snapshot) = &test.snapshot {
                for index in snapshot.temps.keys() {
                    ensure!(
                        index.parse::<usize>().is_ok_and(|i| i < 8),
                        "{}: snapshot temps are indexed 0 to 7, not {index}",
                        test.name
                    );
                }
                for step in &snapshot.history_tail {
                    if let (_, _, Some(outcome), _) = step.parts() {
                        ensure!(
                            ["done", "yielded", "invalid", "error"].contains(&outcome),
                            "{}: a history outcome is done, yielded, invalid or error, not {outcome}",
                            test.name
                        );
                    }
                }
            }
            if let Expect::Exit(exit) = &test.expect {
                ensure!(
                    exit == "true" || exit == "false" || (exit == "timeout" && test.minutes.is_some()),
                    "{}: expect is true, false, timeout (for a timed test) or {{ error = <code> }}",
                    test.name
                );
            }
        }
        Ok(())
    }
}

/// The test package: the suite folder's source tree with the harness's resources added.
pub(super) fn build_package(dir: &Path) -> Result<Vec<u8>> {
    let mut tree = plumb_source::SourceTree::read(&dir.join("source"))?;
    harness::add_to(&mut tree);
    let manifest = plumb_source::Manifest::of(&tree)?;
    ensure!(
        manifest.names == plumb_source::Names::Package && !manifest.omit_unchanged,
        "a test package's source tree must use names = \"package\""
    );
    let (writer, _) = plumb_source::build(&tree, &Default::default())?.package(None)?;
    Ok(writer.write()?)
}

#[cfg(test)]
mod tests {
    use plumb_core::{Package, ResourceKey, TypeId};
    use serde_json::json;

    use super::super::differential;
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
            let suite = Suite::read(&dir).unwrap();
            let bytes = build_package(&dir).unwrap();
            let package = Package::parse(bytes.clone()).unwrap();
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
            for (_, outcome) in differential::run_suite(bytes, &suite, None).unwrap() {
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

    fn error() -> ErrorSnapshot {
        use plumb_debugger_protocol::{FrameSnapshot, Step};
        let frame = |tree, node, params: &[u16], locals: &[u16]| FrameSnapshot {
            tree,
            tree_flag: false,
            node,
            state: 0,
            stack_object: 0,
            objects: [0; 3],
            owner_guid: None,
            params: params.to_vec(),
            locals: locals.to_vec(),
        };
        let step = |tree, node, outcome, result| Step {
            tree,
            node,
            depth: 1,
            outcome,
            result,
        };
        ErrorSnapshot {
            seq: 0,
            code: 38,
            repeats: 0,
            at_ms: 0,
            game_state: 0,
            in_test: true,
            thread: 1,
            depth: 3,
            iterations: 0,
            temps: [7, 9, 0, 0, 0, 0, 0, 0],
            frames: vec![
                frame(0x0F21, 2, &[11, 22], &[3]),
                frame(0x0F20, 3, &[], &[5]),
                frame(0x0E00, 0, &[], &[]),
            ],
            frames_truncated: false,
            history: vec![
                step(0x0E00, 0, StepOutcome::Done, Some(true)),
                step(0x0F20, 2, StepOutcome::Done, Some(false)),
                step(0x0F21, 2, StepOutcome::Error, None),
            ],
        }
    }

    fn spec(text: &str) -> SnapshotSpec {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn a_snapshot_matches_a_prefix_of_frames_and_a_suffix_of_history() {
        let ok = spec(
            "frames = [{ tree = 0x0F21, node = 2, params = [11, 22], locals = [3] }, { tree = 0x0F20, node = 3 }]
             temps = { 0 = 7, 1 = 9 }
             history_tail = [[0x0F20, 2, \"done\", false], [0x0F21, 2, \"error\"]]",
        );
        assert_eq!(ok.check(&error()), Ok(()));
        assert_eq!(SnapshotSpec::default().check(&error()), Ok(()));
        assert_eq!(spec("history_tail = [[0x0F21, 2]]").check(&error()), Ok(()));
    }

    #[test]
    fn a_snapshot_says_what_differs() {
        let check = |text: &str| spec(text).check(&error()).unwrap_err();
        assert!(check("frames = [{ tree = 0x0F21, node = 1 }]").contains("frame 0 is at tree 0x0f21 node 2"));
        assert!(check("frames = [{ tree = 0x0F21, node = 2, params = [11] }]").contains("frame 0 params are [11, 22]"));
        assert!(check("frames = [{ tree = 0x0F21, node = 2, locals = [4] }]").contains("locals are [3], expected [4]"));
        assert!(check("frames = [{ tree = 1, node = 0 }, { tree = 2, node = 0 }, { tree = 3, node = 0 }, { tree = 4, node = 0 }]").contains("at least 4"));
        assert!(check("temps = { 1 = 8 }").contains("temp 1 is 9, expected 8"));
        assert!(check("temps = { 8 = 0 }").contains("0 to 7"));
        assert!(check("history_tail = [[0x0F21, 2, \"done\"]]").contains("error result None"));
        assert!(check("history_tail = [[0x0F20, 2, \"done\", true], [0x0F21, 2]]").contains("result Some(false)"));
        assert!(check("history_tail = [[0x0F20, 3], [0x0F21, 2]]").contains("tree 0x0f20 node 2"));
        assert!(check("history_tail = [[1, 1], [1, 1], [1, 1], [1, 1]]").contains("at least 4"));
    }

    #[test]
    fn values_compare_as_16_bit_words() {
        let mut e = error();
        e.frames[0].locals = vec![0xFFFF];
        e.temps[2] = 0xFFFE;
        let found = spec("frames = [{ tree = 0x0F21, node = 2, locals = [-1] }]\ntemps = { 2 = -2 }");
        assert_eq!(found.check(&e), Ok(()));
    }

    #[test]
    fn snapshots_are_read_from_the_suite_and_checked() {
        let text =
            |snapshot: &str| format!("name = \"x\"\n[[test]]\ntree = 0x0F00\nname = \"t\"\nsnapshot = {snapshot}\n");
        let suite: Suite = toml::from_str(&text("{ temps = { 0 = 1 }, history_tail = [[1, 2, \"error\"]] }")).unwrap();
        assert!(suite.check().is_ok());
        assert!(suite.tests[0].snapshot.is_some());
        let bad_temp: Suite = toml::from_str(&text("{ temps = { 9 = 1 } }")).unwrap();
        assert!(bad_temp.check().is_err());
        let bad_outcome: Suite = toml::from_str(&text("{ history_tail = [[1, 2, \"threw\"]] }")).unwrap();
        assert!(bad_outcome.check().is_err());
        assert!(toml::from_str::<Suite>(&text("{ stack = [] }")).is_err());
    }

    #[test]
    fn suites_need_plain_names_and_meetable_expectations() {
        let suite = |text: &str| toml::from_str::<Suite>(text).unwrap().check();
        assert!(suite("name = \"basic-1\"\ntest = []\n").is_ok());
        assert!(suite("name = \"../x\"\ntest = []\n").is_err());
        assert!(suite("name = \"\"\ntest = []\n").is_err());
        let one = |expect: &str, minutes: &str| {
            suite(&format!(
                "name = \"x\"\n[[test]]\ntree = 0x0F00\nname = \"t\"\nexpect = {expect}\n{minutes}"
            ))
        };
        assert!(one("\"false\"", "").is_ok());
        assert!(one("{ error = 38 }", "").is_ok());
        assert!(one("\"timeout\"", "minutes = 60\n").is_ok());
        assert!(one("\"timeout\"", "").is_err());
        assert!(one("\"maybe\"", "").is_err());
    }
}

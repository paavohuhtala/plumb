//! An in-game test suite's folder: `suite.toml` and the test package's source tree in `source/`
//! (`docs/in-game-tests.md`).

use std::path::Path;

use anyhow::{Context as _, Result, ensure};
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

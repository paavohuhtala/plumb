//! Running a suite's tests in the game through the plugin, and their results: a line per test, and
//! the interpreter's outcome next to the game's.

use std::time::Duration;

use anyhow::Result;
use serde_json::{Value, json};

use super::{Client, Suite, SuiteTest, differential, harness};

pub(super) struct RunOptions<'a> {
    pub filter: Option<&'a str>,
    /// The longest a timed test may take in real time.
    pub wall: Duration,
    pub json: bool,
}

/// One test's result, as `--json` prints it.
#[derive(serde::Serialize)]
pub(super) struct TestResult {
    pub tree: u16,
    pub name: String,
    pub passed: bool,
    /// `true`, `false`, `error`, `timeout`, or `failed` when the harness couldn't run it.
    pub result: String,
    pub me: Option<u64>,
    pub reports: Value,
    pub error: Value,
    /// Game minutes a timed test ran.
    pub minutes: Option<i64>,
    /// Why the harness couldn't run the test.
    pub message: Option<String>,
    /// With `--vm`, the interpreter's outcome, and how it differs from the game's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vm: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vm_difference: Option<String>,
}

/// Prints a progress line: on stderr when stdout carries the JSON report.
pub(super) fn progress(line: &str, json: bool) {
    if json {
        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

/// Runs each test and prints a line for it.
pub(super) fn run_suite(client: &mut Client, suite: &Suite, options: &RunOptions) -> Result<Vec<TestResult>> {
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
        progress(&describe(&result), options.json);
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
pub(super) fn result_of(test: &SuiteTest, outcome: &Value, minutes: Option<i64>) -> TestResult {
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
pub(super) fn describe(result: &TestResult) -> String {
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

/// Attaches the interpreter's outcome to each game result and prints the tests where they differ.
pub(super) fn compare(results: &mut [TestResult], vm: Vec<(usize, Value)>, json: bool) {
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
            progress(&format!("VM differs 0x{:04X} {}: {d}", result.tree, result.name), json);
        }
        result.vm = Some(outcome);
    }
    progress(
        &format!("{differ} of {} tests differ in the interpreter", results.len()),
        json,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(toml: &str) -> SuiteTest {
        let suite: Suite =
            toml::from_str(&format!("name = \"x\"\n[[test]]\ntree = 0x0F01\nname = \"t\"\n{toml}")).unwrap();
        suite.tests.into_iter().next().unwrap()
    }

    #[test]
    fn a_test_passes_on_its_expectation_and_every_check() {
        let t = test("");
        let pass = result_of(
            &t,
            &json!({ "result": "true", "me": 7, "reports": [{ "check": 1, "actual": 2, "expected": 2 }] }),
            None,
        );
        assert!(pass.passed);
        assert_eq!(pass.me, Some(7));
        assert_eq!(describe(&pass), "pass 0x0F01 t (true, 1 checks)");

        let bad_check = result_of(
            &t,
            &json!({ "result": "true", "reports": [
                { "check": 1, "actual": 2, "expected": 2 },
                { "check": 2, "actual": 5, "expected": 4 },
            ] }),
            None,
        );
        assert!(!bad_check.passed);
        assert_eq!(
            describe(&bad_check),
            "FAIL 0x0F01 t (true, 2 checks; check 2: 5 (expected 4))"
        );

        let wrong_exit = result_of(&t, &json!({ "result": "false" }), Some(30));
        assert!(!wrong_exit.passed);
        assert_eq!(
            describe(&wrong_exit),
            "FAIL 0x0F01 t (false after 30 game minutes, 0 checks)"
        );
    }

    #[test]
    fn results_say_what_the_tree_did() {
        let t = test("expect = { error = 38 }\n");
        let error = result_of(
            &t,
            &json!({ "result": "error", "error": { "code": 38, "tree": 0x0F05, "node": 3 } }),
            None,
        );
        assert!(error.passed);
        assert_eq!(
            describe(&error),
            "pass 0x0F01 t (error 38 at tree 0x0F05 node 3, 0 checks)"
        );

        let timeout = result_of(&test("minutes = 60\n"), &json!({ "result": "timeout" }), Some(60));
        assert_eq!(
            describe(&timeout),
            "FAIL 0x0F01 t (timed out after 60 game minutes, 0 checks)"
        );

        let skipped = result_of(&test(""), &json!({ "result": "skipped", "message": "no lot" }), None);
        assert_eq!(describe(&skipped), "skip 0x0F01 t (skipped: no lot, 0 checks)");

        let unknown = result_of(&test(""), &json!({}), None);
        assert_eq!(unknown.result, "?");
        assert!(!unknown.passed);
    }

    #[test]
    fn comparing_attaches_the_interpreter_outcome() {
        let t = test("");
        let mut results = vec![
            result_of(&t, &json!({ "result": "true", "reports": [] }), None),
            result_of(&t, &json!({ "result": "true", "reports": [] }), None),
        ];
        let vm = vec![
            (0, json!({ "result": "true", "reports": [] })),
            (1, json!({ "result": "skipped", "message": "unmodelled" })),
        ];
        compare(&mut results, vm, true);
        assert!(results.iter().all(|r| r.vm.is_some()));
        assert_eq!(results[1].vm_difference, None, "a skipped test isn't compared");
    }
}

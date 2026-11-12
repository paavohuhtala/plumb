//! Running a suite's tests in the game through the plugin, and their results: a line per test, and
//! the interpreter's outcome next to the game's.

use std::time::Duration;

use anyhow::{Context as _, Result};
use plumb_api::{GameTestResult, TestOutcome, TestResultKind};
use plumb_debugger_protocol::ErrorsReply;
use serde_json::{Value, json};

use super::{Client, Suite, SuiteTest, differential, harness};

pub(super) struct RunOptions<'a> {
    pub filter: Option<&'a str>,
    /// The longest a timed test may take in real time.
    pub wall: Duration,
    pub json: bool,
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
pub(super) fn run_suite(client: &mut Client, suite: &Suite, options: &RunOptions) -> Result<Vec<GameTestResult>> {
    let mut results = Vec::new();
    let mut controller = None;
    let mut clock = harness::Clock::new(Duration::from_secs(60));
    for test in &suite.tests {
        if options.filter.is_some_and(|f| !test.name.contains(f)) {
            continue;
        }
        let result =
            run_one(client, test, options, &mut controller, &mut clock).unwrap_or_else(|error| GameTestResult {
                tree: test.tree,
                name: test.name.clone(),
                passed: false,
                outcome: TestOutcome::failed(format!("{error:#}")),
                minutes: None,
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
) -> Result<GameTestResult> {
    let mut request = json!({ "cmd": "run_test", "tree": test.tree, "args": test.args });
    // Where the plugin's error store stands, so the test's own errors can be told apart.
    let errors_from = match test.snapshot {
        Some(_) => Some(errors_reply(client, 0, 1, 0)?.next),
        None => None,
    };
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
    let mut result = result_of(test, &outcome, minutes);
    if let (Some(spec), Some(from)) = (&test.snapshot, errors_from) {
        let error = errors_reply(client, from, 8, 1024)?.errors.into_iter().next();
        let problem = match error {
            Some(error) => spec.check(&error).err(),
            None => Some("the plugin kept no error".to_owned()),
        };
        if let Some(problem) = problem {
            result.passed = false;
            result.outcome.message = Some(format!("snapshot: {problem}"));
        }
    }
    Ok(result)
}

/// The plugin's error store from `since` on.
fn errors_reply(client: &mut Client, since: u64, limit: u8, history: u16) -> Result<ErrorsReply> {
    let reply = client.request(json!({ "cmd": "errors", "since": since, "limit": limit, "history": history }))?;
    serde_json::from_value(reply).context("reading the plugin's errors")
}

/// The outcome the plugin (or the interpreter) replied with, typed; a reply that doesn't read as
/// one is a failure to run the test.
pub(super) fn outcome_of(reply: &Value) -> TestOutcome {
    // Absent and null fields are the same; the `ok` of a reply isn't part of the outcome.
    let fields = reply.as_object().into_iter().flatten();
    let fields: serde_json::Map<String, Value> = fields
        .filter(|(k, v)| !v.is_null() && *k != "ok")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    serde_json::from_value(Value::Object(fields))
        .unwrap_or_else(|error| TestOutcome::failed(format!("the outcome {reply} doesn't read: {error}")))
}

/// A test's result from the outcome the plugin (or the interpreter) gave.
pub(super) fn result_of(test: &SuiteTest, reply: &Value, minutes: Option<i64>) -> GameTestResult {
    let outcome = outcome_of(reply);
    let checks_pass = outcome.reports.iter().all(|r| r.actual == r.expected);
    GameTestResult {
        tree: test.tree,
        name: test.name.clone(),
        passed: outcome.result != TestResultKind::Failed && test.expect.matches(reply) && checks_pass,
        outcome,
        minutes: minutes.and_then(|m| u32::try_from(m).ok()),
        vm: None,
        vm_difference: None,
    }
}

/// A result's line: pass or FAIL, the tree, the name, what it did and the failed checks.
pub(super) fn describe(result: &GameTestResult) -> String {
    let outcome = &result.outcome;
    let message = outcome.message.as_deref().unwrap_or("");
    let got = match outcome.result {
        TestResultKind::Error => {
            let (code, tree, node) = outcome
                .error
                .map_or((None, None, None), |e| (Some(e.code), e.tree, e.node));
            format!(
                "error {} at tree 0x{:04X} node {}",
                shown(code),
                tree.unwrap_or(0),
                shown(node)
            )
        }
        TestResultKind::Timeout => format!("timed out after {} game minutes", result.minutes.unwrap_or(0)),
        TestResultKind::Failed => format!("couldn't run: {message}"),
        TestResultKind::Unmodelled => format!("unmodelled: {message}"),
        TestResultKind::Skipped => format!("skipped: {message}"),
        other => match result.minutes {
            Some(minutes) => format!("{other} after {minutes} game minutes"),
            None => other.to_string(),
        },
    };
    let bad: Vec<String> = outcome
        .reports
        .iter()
        .filter(|r| r.actual != r.expected)
        .map(|r| format!("check {}: {} (expected {})", r.check, r.actual, r.expected))
        .collect();
    // What a passing kind has to say besides: a snapshot that didn't match.
    let note = match outcome.result {
        TestResultKind::Failed | TestResultKind::Unmodelled | TestResultKind::Skipped => String::new(),
        _ => outcome.message.as_deref().map(|m| format!("; {m}")).unwrap_or_default(),
    };
    format!(
        "{} 0x{:04X} {} ({got}, {} checks{}{}{note})",
        match (result.passed, outcome.result) {
            (_, TestResultKind::Skipped) => "skip",
            (true, _) => "pass",
            (false, _) => "FAIL",
        },
        result.tree,
        result.name,
        outcome.reports.len(),
        if bad.is_empty() { "" } else { "; " },
        bad.join("; ")
    )
}

/// A number, or `null` as JSON writes a missing one.
fn shown(n: Option<impl std::fmt::Display>) -> String {
    n.map_or_else(|| "null".to_owned(), |n| n.to_string())
}

/// Attaches the interpreter's outcome to each game result and prints the tests where they differ.
pub(super) fn compare(results: &mut [GameTestResult], vm: Vec<(usize, Value)>, json: bool) {
    let mut differ = 0;
    for (result, (_, outcome)) in results.iter_mut().zip(vm) {
        let game = json!({
            "result": result.outcome.result,
            "reports": result.outcome.reports,
            "error": result.outcome.error,
        });
        if outcome["result"] != "skipped" {
            result.vm_difference = differential::difference(&game, &outcome);
        }
        if let Some(d) = &result.vm_difference {
            differ += 1;
            progress(&format!("VM differs 0x{:04X} {}: {d}", result.tree, result.name), json);
        }
        result.vm = Some(outcome_of(&outcome));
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
            &json!({ "ok": true, "result": "true", "me": 7, "reports": [{ "check": 1, "actual": 2, "expected": 2 }] }),
            None,
        );
        assert!(pass.passed);
        assert_eq!(pass.outcome.me, Some(7));
        assert_eq!(describe(&pass), "pass 0x0F01 t (true, 1 checks)");

        let bad_check = result_of(
            &t,
            &json!({ "result": "true", "reports": [
                { "check": 1, "actual": 2, "expected": 2 },
                { "check": 2, "actual": -5, "expected": 4 },
            ] }),
            None,
        );
        assert!(!bad_check.passed);
        assert_eq!(
            describe(&bad_check),
            "FAIL 0x0F01 t (true, 2 checks; check 2: -5 (expected 4))"
        );

        let wrong_exit = result_of(&t, &json!({ "result": "false", "error": null }), Some(30));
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
    }

    #[test]
    fn unreadable_outcomes_fail() {
        for reply in [
            json!({}),
            json!({ "result": "maybe" }),
            json!({ "result": "true", "reports": [{ "check": 1, "actual": "x", "expected": 2 }] }),
        ] {
            let result = result_of(&test(""), &reply, None);
            assert!(!result.passed, "{reply}");
            assert_eq!(result.outcome.result, TestResultKind::Failed);
            assert!(describe(&result).starts_with("FAIL 0x0F01 t (couldn't run: the outcome"));
        }
    }

    #[test]
    fn comparing_attaches_the_interpreter_outcome() {
        let t = test("");
        let mut results = vec![
            result_of(&t, &json!({ "result": "true", "reports": [] }), None),
            result_of(&t, &json!({ "result": "true", "reports": [] }), None),
            result_of(&t, &json!({ "result": "true", "reports": [] }), None),
        ];
        let vm = vec![
            (0, json!({ "result": "true", "me": 1, "reports": [] })),
            (1, json!({ "result": "false", "me": 1, "reports": [] })),
            (
                2,
                json!({ "result": "skipped", "message": "timed tests need the clock" }),
            ),
        ];
        compare(&mut results, vm, true);
        assert!(results.iter().all(|r| r.vm.is_some()));
        assert_eq!(results[0].vm_difference, None);
        assert_eq!(results[1].vm_difference.as_deref(), Some("game true, VM false"));
        assert_eq!(results[2].vm_difference, None, "a skipped test isn't compared");
        assert_eq!(results[2].vm.as_ref().unwrap().result, TestResultKind::Skipped);
    }
}

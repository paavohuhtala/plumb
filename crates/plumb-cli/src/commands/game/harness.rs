//! The harness's own resources, the test controller and timed tests, for `plumb game test`
//! (`docs/in-game-tests.md`).

use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use plumb_source::SourceTree;
use serde_json::{Value, json};

use super::{Client, Speed, set_speed};

/// Reports the minute of the day as check 1.
const CLOCK_TREE: u16 = 0x0FFC;
/// Creates the controller out of the world and reports its ID as check 1.
const CREATE_CONTROLLER_TREE: u16 = 0x0FFE;
/// How often a timed test's progress and the clock are read.
const POLL: Duration = Duration::from_millis(100);
const CLOCK_POLL: Duration = Duration::from_millis(250);

/// The harness's resources (`harness/`), added to every test package.
const FILES: &[(&str, &str)] = &[
    ("global/group.toml", include_str!("harness/global/group.toml")),
    (
        "global/bhav/0FFB plumb-test-reset-sleep.sasm",
        include_str!("harness/global/bhav/0FFB plumb-test-reset-sleep.sasm"),
    ),
    (
        "global/bhav/0FFC plumb-test-clock.sasm",
        include_str!("harness/global/bhav/0FFC plumb-test-clock.sasm"),
    ),
    (
        "global/bhav/0FFD plumb-test-timed-host.sasm",
        include_str!("harness/global/bhav/0FFD plumb-test-timed-host.sasm"),
    ),
    (
        "global/bhav/0FFE plumb-test-create-controller.sasm",
        include_str!("harness/global/bhav/0FFE plumb-test-create-controller.sasm"),
    ),
    (
        "global/bhav/0FFF plumb-test-report.sasm",
        include_str!("harness/global/bhav/0FFF plumb-test-report.sasm"),
    ),
    (
        "objects/plumb-test-controller/group.toml",
        include_str!("harness/objects/plumb-test-controller/group.toml"),
    ),
    (
        "objects/plumb-test-controller/objd/41A7 plumb-test-controller.toml",
        include_str!("harness/objects/plumb-test-controller/objd/41A7 plumb-test-controller.toml"),
    ),
    (
        "objects/plumb-test-controller/objf/41A7.toml",
        include_str!("harness/objects/plumb-test-controller/objf/41A7.toml"),
    ),
    (
        "objects/plumb-test-controller/bhav/1000 function-main.sasm",
        include_str!("harness/objects/plumb-test-controller/bhav/1000 function-main.sasm"),
    ),
];

/// Adds the harness's resources to a suite's source tree. A suite's own file for the same
/// resource (same folder and instance) wins.
pub fn add_to(tree: &mut SourceTree) {
    for (path, text) in FILES {
        if !tree
            .files
            .keys()
            .any(|existing| resource_of(existing) == resource_of(path))
        {
            tree.files.insert((*path).to_owned(), text.as_bytes().to_vec());
        }
    }
}

/// A source file's folder and instance: its path up to the first space or dot of the file name.
fn resource_of(path: &str) -> &str {
    let name_at = path.rfind('/').map_or(0, |i| i + 1);
    let end = path[name_at..].find([' ', '.']).map_or(path.len(), |i| name_at + i);
    &path[..end]
}

/// The test controller's object ID, creating it the first time.
pub fn controller(client: &mut Client, id: &mut Option<u16>) -> Result<u16> {
    if let Some(id) = *id {
        return Ok(id);
    }
    let created = client.request(json!({ "cmd": "run_test", "tree": CREATE_CONTROLLER_TREE }))?;
    ensure!(
        created["result"] == "true",
        "creating the test controller returned {}",
        created["result"]
    );
    let found = created["reports"][0]["actual"]
        .as_u64()
        .filter(|&id| id != 0)
        .context("creating the test controller reported no object")? as u16;
    eprintln!("test controller is object {found}");
    *id = Some(found);
    Ok(found)
}

/// The game clock's minute of the day.
fn clock(client: &mut Client) -> Result<i64> {
    let outcome = client.request(json!({ "cmd": "run_test", "tree": CLOCK_TREE }))?;
    outcome["reports"][0]["actual"]
        .as_i64()
        .context("the clock tree reported nothing")
}

/// Whether the clock is running at ultra speed; timed tests set it once and pause afterwards.
pub struct Clock {
    running: bool,
    timeout: Duration,
}

impl Clock {
    pub fn new(timeout: Duration) -> Self {
        Self {
            running: false,
            timeout,
        }
    }

    fn run(&mut self, client: &mut Client) -> Result<()> {
        if !self.running {
            set_speed(client, Speed::Ultra, self.timeout)?;
            self.running = true;
        }
        Ok(())
    }

    pub fn pause(&mut self, client: &mut Client) -> Result<()> {
        if self.running {
            set_speed(client, Speed::Pause, self.timeout)?;
            self.running = false;
        }
        Ok(())
    }
}

/// Runs a timed test: pushes it onto the object's thread, runs the clock, and waits for it to
/// return or for `minutes` game minutes, or `wall` of real time, to pass. Returns the outcome and
/// the game minutes it took.
pub fn run_timed(
    client: &mut Client,
    clock_state: &mut Clock,
    mut push: Value,
    minutes: u32,
    wall: Duration,
) -> Result<(Value, i64)> {
    clock_state.run(client)?;
    push["cmd"] = json!("push_test");
    let mut last = clock(client)?;
    let mut elapsed = 0i64;
    client.request(push)?;
    let deadline = Instant::now() + wall;
    let mut next_clock = Instant::now() + CLOCK_POLL;
    loop {
        std::thread::sleep(POLL);
        let status = client.request(json!({ "cmd": "timed_status" }))?;
        if status["result"] != "running" {
            return Ok((status, elapsed));
        }
        if Instant::now() >= next_clock {
            let now = clock(client)?;
            elapsed += (now - last).rem_euclid(24 * 60);
            last = now;
            next_clock = Instant::now() + CLOCK_POLL;
        }
        if elapsed >= minutes as i64 || Instant::now() >= deadline {
            let status = client.request(json!({ "cmd": "timed_status", "abort": true }))?;
            if status["result"] == "running" {
                bail!("the timed test didn't stop");
            }
            settle(client, last)?;
            return Ok((status, elapsed));
        }
    }
}

/// Lets the clock run on for a game minute after an abort. The interrupted tree's Sleep then
/// resumes and clears the object's sleep counter, which the aborted test's Sleep left set; until
/// it does, the next pushed tree's first Sleep ends at once.
fn settle(client: &mut Client, from: i64) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while clock(client)? == from && Instant::now() < deadline {
        std::thread::sleep(POLL);
    }
    let minute = clock(client)?;
    while clock(client)? == minute && Instant::now() < deadline {
        std::thread::sleep(POLL);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resources_match_by_folder_and_instance() {
        assert_eq!(
            resource_of("global/bhav/0FFF plumb-test-report.sasm"),
            "global/bhav/0FFF"
        );
        assert_eq!(resource_of("global/bhav/0FFF report.sasm"), "global/bhav/0FFF");
        assert_eq!(resource_of("global/group.toml"), "global/group");
        assert_eq!(resource_of("objects/x/objf/41A7.toml"), "objects/x/objf/41A7");
    }

    #[test]
    fn the_harness_builds() {
        let mut tree = SourceTree {
            files: [(
                "package.toml".to_owned(),
                b"index = \"long\"\nnames = \"package\"\n".to_vec(),
            )]
            .into(),
        };
        add_to(&mut tree);
        assert_eq!(tree.files.len(), FILES.len() + 1);
        plumb_source::build(&tree, &Default::default()).unwrap();
    }
}

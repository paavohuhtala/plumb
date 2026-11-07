//! The plugin's control channel: a named pipe per running game, one JSON request and reply per
//! line (`docs/debugger.md#control-channel`).

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail, ensure};
use serde_json::{Value, json};

use super::session::interrupted;

const PIPE_DIR: &str = r"\\.\pipe\";
const PIPE_PREFIX: &str = "plumb-game-";

/// The control pipes of running games.
pub(super) fn running_pipes() -> Result<Vec<String>> {
    Ok(std::fs::read_dir(PIPE_DIR)?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| is_control_pipe(name))
        .collect())
}

fn is_control_pipe(name: &str) -> bool {
    name.starts_with(PIPE_PREFIX)
}

/// A connection to the plugin's control channel.
pub(super) struct Client {
    reader: BufReader<File>,
    writer: File,
}

impl Client {
    /// Waits for a game's control pipe to appear and connects to it.
    pub fn connect(timeout: Duration) -> Result<Self> {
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

    pub fn connect_running() -> Result<Self> {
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
    pub fn request(&mut self, request: Value) -> Result<Value> {
        ensure!(!interrupted(), "interrupted");
        let mut line = request.to_string();
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        let mut reply = String::new();
        ensure!(
            self.reader.read_line(&mut reply)? > 0,
            "the game closed the control channel"
        );
        reply_of(&request, &reply)
    }
}

/// A reply line's value, or the plugin's error for the request.
fn reply_of(request: &Value, line: &str) -> Result<Value> {
    let reply: Value = serde_json::from_str(line)?;
    if reply["ok"] != Value::Bool(true) {
        bail!("the game refused {request}: {}", reply["error"]);
    }
    Ok(reply)
}

/// Polls the game's state until `done` accepts it, waiting out requests that fail while the game
/// is busy loading.
pub(super) fn wait_for(
    client: &mut Client,
    timeout: Duration,
    what: &str,
    done: impl Fn(&Value) -> bool,
) -> Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_pipes_are_found_by_prefix() {
        assert!(is_control_pipe("plumb-game-1234"));
        assert!(!is_control_pipe("plumb-daemon"));
        assert!(!is_control_pipe("mojo.1234"));
    }

    #[test]
    fn replies_carry_the_plugin_error() {
        let request = json!({ "cmd": "state" });
        let reply = reply_of(&request, "{\"ok\":true,\"state\":1}\n").unwrap();
        assert_eq!(reply["state"], 1);
        let error = reply_of(&request, "{\"ok\":false,\"error\":\"no lot\"}").unwrap_err();
        assert_eq!(error.to_string(), "the game refused {\"cmd\":\"state\"}: \"no lot\"");
        assert!(reply_of(&request, "{\"state\":1}").is_err());
        assert!(reply_of(&request, "not json").is_err());
    }
}

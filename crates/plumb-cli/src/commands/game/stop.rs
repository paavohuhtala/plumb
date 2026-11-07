//! `plumb game stop`: quit the running game without saving, ending its process if it doesn't.

use std::process::Command as Process;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use serde_json::json;

use super::{Client, running_pipes};

pub(super) fn run(mut client: Client) -> Result<()> {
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

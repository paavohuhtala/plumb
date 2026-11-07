//! Lot mode and game speed in the running game, set through the lot UI's messages
//! (`plumb game mode`, `plumb game speed`).

use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use clap::ValueEnum;
use serde_json::{Value, json};

use super::Client;
use super::client::wait_for;
use super::state::lot_mode;

/// Framework messages behind the lot UI's key bindings.
const MESSAGE_MODE: u32 = 0x6ca2_9aba;
const MESSAGE_PAUSE: u32 = 0x6ca2_9b13;
const MESSAGE_SPEED: u32 = 0x6ca2_9b2d;

/// How long to wait for a posted message to take effect before posting it again: the lot's UI
/// ignores mode messages until it has finished setting up, a few seconds after the lot loads.
const REPOST_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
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
    pub(super) fn lot_mode(self) -> u32 {
        match self {
            Self::Live => 2,
            Self::Buy => 3,
            Self::Build => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Speed {
    #[value(name = "1")]
    Normal,
    #[value(name = "2")]
    Fast,
    #[value(name = "3")]
    Ultra,
    Pause,
}

impl Speed {
    /// The message that sets it, and the speed the clock then reports (none when paused).
    fn message(self) -> (Value, Option<u64>) {
        match self {
            Self::Pause => (json!({ "cmd": "post", "type": MESSAGE_PAUSE }), None),
            Self::Normal => (json!({ "cmd": "post", "type": MESSAGE_SPEED, "data1": 0 }), Some(1)),
            Self::Fast => (json!({ "cmd": "post", "type": MESSAGE_SPEED, "data1": 1 }), Some(2)),
            Self::Ultra => (json!({ "cmd": "post", "type": MESSAGE_SPEED, "data1": 2 }), Some(3)),
        }
    }
}

/// Whether the state's clock runs at `target`, or is paused when there is none.
fn speed_reached(state: &Value, target: Option<u64>) -> bool {
    match target {
        None => state["paused"].as_bool() == Some(true),
        Some(speed) => state["paused"].as_bool() == Some(false) && state["speed"].as_u64() == Some(speed),
    }
}

/// `plumb game speed`: switches the lot to Live mode if it isn't, then sets the speed.
pub(super) fn speed(speed: Speed) -> Result<()> {
    let mut client = Client::connect_running()?;
    let timeout = Duration::from_secs(60);
    if lot_mode(&client.request(json!({ "cmd": "state" }))?) != Some(Mode::Live.lot_mode()) {
        switch_mode(&mut client, Mode::Live, timeout)?;
    }
    set_speed(&mut client, speed, timeout)
}

pub(super) fn switch_mode(client: &mut Client, mode: Mode, timeout: Duration) -> Result<()> {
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
pub(super) fn set_speed(client: &mut Client, speed: Speed, timeout: Duration) -> Result<()> {
    let deadline = Instant::now() + timeout;
    let (message, target) = speed.message();
    let done = move |s: &Value| speed_reached(s, target);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_map_to_their_messages_and_reports() {
        let modes = [Mode::Live, Mode::Buy, Mode::Build];
        assert_eq!(modes.map(Mode::message_data), [0, 1, 2]);
        assert_eq!(modes.map(Mode::lot_mode), [2, 3, 4]);
    }

    #[test]
    fn speeds_are_reached_when_the_clock_reports_them() {
        let (message, target) = Speed::Fast.message();
        assert_eq!(message["type"], MESSAGE_SPEED);
        assert_eq!(message["data1"], 1);
        assert!(speed_reached(&json!({ "paused": false, "speed": 2 }), target));
        assert!(!speed_reached(&json!({ "paused": true, "speed": 2 }), target));
        assert!(!speed_reached(&json!({ "paused": false, "speed": 3 }), target));

        let (message, target) = Speed::Pause.message();
        assert_eq!(message["type"], MESSAGE_PAUSE);
        assert!(message.get("data1").is_none());
        assert!(speed_reached(&json!({ "paused": true, "speed": 2 }), target));
        assert!(!speed_reached(&json!({ "paused": false }), target));
        assert!(!speed_reached(&json!({}), target));
    }
}

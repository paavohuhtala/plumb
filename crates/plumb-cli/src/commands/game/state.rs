//! `plumb game state`, and reading the plugin's state reply.

use anyhow::{Context as _, Result};
use plumb_api::GameState;
use serde_json::{Value, json};

use super::Client;

/// Game state IDs (`docs/research/game-automation.md#game-states`).
pub(super) const STATE_NEIGHBORHOOD: u32 = 0xabea_28c7;
pub(super) const STATE_LOT: u32 = 0x0bea_28c2;
/// Lot modes outside a lot: between screens, and the neighbourhood view.
pub(super) const MODE_NONE: u32 = 0;
pub(super) const MODE_NEIGHBORHOOD: u32 = 8;

/// Prints the running game's state.
pub(super) fn print() -> Result<()> {
    print_state(&mut Client::connect_running()?)
}

/// Asks the game for its state and prints it as JSON.
pub(super) fn print_state(client: &mut Client) -> Result<()> {
    let state = game_state(client.request(json!({ "cmd": "state" }))?)?;
    println!("{}", serde_json::to_string_pretty(&state)?);
    Ok(())
}

/// The plugin's `state` reply, typed.
fn game_state(reply: Value) -> Result<GameState> {
    serde_json::from_value(reply).context("reading the game's state")
}

pub(super) fn state_id(state: &Value) -> Option<u32> {
    state["state"].as_u64().map(|v| v as u32)
}

pub(super) fn lot_mode(state: &Value) -> Option<u32> {
    state["lot_mode"].as_u64().map(|v| v as u32)
}

/// Whether the state is a loaded lot, past the screens between the neighbourhood and the lot.
pub(super) fn on_lot(state: &Value) -> bool {
    state_id(state) == Some(STATE_LOT)
        && lot_mode(state).is_some_and(|mode| mode != MODE_NONE && mode != MODE_NEIGHBORHOOD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lot_is_loaded_once_its_mode_is_set() {
        assert!(on_lot(&json!({ "state": STATE_LOT, "lot_mode": 2 })));
        assert!(!on_lot(&json!({ "state": STATE_LOT, "lot_mode": MODE_NONE })));
        assert!(!on_lot(&json!({ "state": STATE_LOT, "lot_mode": MODE_NEIGHBORHOOD })));
        assert!(!on_lot(&json!({ "state": STATE_LOT })));
        assert!(!on_lot(&json!({ "state": STATE_NEIGHBORHOOD, "lot_mode": 2 })));
        assert_eq!(
            state_id(&json!({ "state": STATE_NEIGHBORHOOD })),
            Some(STATE_NEIGHBORHOOD)
        );
        assert_eq!(lot_mode(&json!({})), None);
    }

    #[test]
    fn state_replies_read_as_game_states() {
        let reply = json!({
            "ok": true, "state": STATE_LOT, "lot_mode": 2, "paused": false, "speed": 3,
            "intro_skipped": true, "notice_skipped": true,
        });
        let state = game_state(reply).unwrap();
        assert_eq!(
            (state.state, state.lot_mode, state.speed),
            (STATE_LOT, Some(2), Some(3))
        );
        let loading = json!({
            "ok": true, "state": 0, "lot_mode": null, "paused": null, "speed": null,
            "intro_skipped": false, "notice_skipped": false,
        });
        assert_eq!(game_state(loading).unwrap().paused, None);
        assert!(game_state(json!({ "ok": true })).is_err());
    }
}

//! `plumb game state`, and reading the plugin's state reply.

use anyhow::Result;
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
    println!("{}", Client::connect_running()?.request(json!({ "cmd": "state" }))?);
    Ok(())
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
}

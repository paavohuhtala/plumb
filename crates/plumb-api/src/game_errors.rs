//! The VM errors the running game's debugger plugin kept: what `game_errors` returns, with the
//! stack, temps and recent history of each, and the locations resolved to resources and lines.
//! Design: `docs/debugger.md`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Bounded;

/// `game_errors`: the VM errors the running game has raised, newest last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct GameErrorsRequest {
    /// Only errors from this sequence number on: the `next` of an earlier reply. Without it, the
    /// newest errors the plugin has kept.
    #[serde(default)]
    #[ts(type = "number", optional)]
    #[cfg_attr(feature = "clap", arg(long))]
    pub since: Option<u64>,
    /// Most errors to return, the newest (default 8, at most 32).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 8, 32>,
    /// Most steps of history to return with each error (default 32, at most 1024), the newest.
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub history: Bounded<0, 32, 1_024>,
    /// The game's process ID, when several games run; the first one found otherwise.
    #[serde(default)]
    #[ts(optional)]
    #[cfg_attr(feature = "clap", arg(long))]
    pub process: Option<u32>,
}

/// The running games with the debugger plugin: `GET /api/game`, and what the `game_changed`
/// event carries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameProcesses {
    /// Process IDs, ascending; empty while no game runs.
    pub processes: Vec<u32>,
}

/// The errors a game kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameErrors {
    /// A game with the plugin answered. False when none runs (or none with the requested
    /// `process`): `next` is 0 and `errors` empty, so a client that kept a `since` starts over
    /// when a game comes back, whose errors count from 0 again.
    pub running: bool,
    /// The `since` for the next request.
    #[ts(type = "number")]
    pub next: u64,
    /// How many errors from `since` on aren't in `errors`: dropped from the plugin's store of 32, or
    /// older than the newest `limit`.
    #[ts(type = "number")]
    pub dropped: u64,
    /// Oldest first.
    pub errors: Vec<GameError>,
}

/// A VM error and the thread that raised it, as it was at the throw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameError {
    /// Counts the game's errors from 0 over its session.
    #[ts(type = "number")]
    pub seq: u64,
    /// The error code (`docs/research/vm-errors.md`).
    pub code: u16,
    /// The code's message in the game's error dialog; none for a code the game has no message for.
    pub message: Option<String>,
    /// How many more times the same error followed at once, on the same thread and node.
    pub repeats: u32,
    /// When it was thrown, in milliseconds since the Unix epoch.
    #[ts(type = "number")]
    pub at_ms: u64,
    /// The game state ID.
    pub game_state: u32,
    /// An in-game test was running.
    pub in_test: bool,
    /// The VM thread's address, which tells threads apart.
    pub thread: u32,
    /// The thread's frame count, which can exceed `frames`.
    pub depth: u32,
    pub iterations: u32,
    /// The thread's 8 temps.
    pub temps: Vec<u16>,
    /// The thread's frames, top first.
    pub frames: Vec<GameFrame>,
    /// `frames` stops short of `depth`.
    pub frames_truncated: bool,
    /// The nodes the thread ran up to the throw, oldest first; the last is the node that threw.
    /// Empty when the game keeps no history.
    pub history: Vec<GameStep>,
}

/// One frame of a thread's stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameFrame {
    /// The tree and the node it is at: an index, or an exit (`0xFFFD` true, `0xFFFE` false).
    pub at: GameLocation,
    /// The tree ID's flag bit.
    pub tree_flag: bool,
    /// The frame's primitive state word.
    pub state: u32,
    pub stack_object: u16,
    /// The frame's three object IDs; the first is Me.
    pub objects: Vec<u16>,
    /// The GUID of the object definition whose tree table the frame runs in.
    pub owner_guid: Option<u32>,
    pub params: Vec<u16>,
    pub locals: Vec<u16>,
}

/// One node a thread ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameStep {
    pub at: GameLocation,
    /// The thread's frame count when the node ran.
    pub depth: u8,
    pub outcome: GameStepOutcome,
    /// The node's boolean result, when one was recorded.
    pub result: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum GameStepOutcome {
    /// The node finished and the thread went on.
    Done,
    /// The node yielded: it runs again next tick.
    Yielded,
    /// A primitive returned an invalid result.
    Invalid,
    /// The node threw, or hadn't returned when the history was read.
    Error,
}

/// A node in a tree, as far as the game index can place it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GameLocation {
    /// The tree's ID in the frame's tree table.
    pub tree: u16,
    /// `plumb:BHAV/GROUP/INSTANCE`, when the tree's group is known: a global tree's always, a
    /// private or semi-global tree's once its object definition or semi-global group is found.
    pub key: Option<String>,
    /// The tree's name, when the index has the resource.
    pub tree_name: Option<String>,
    /// The group of the object definition whose tree table the tree was placed through, in hex as
    /// the tree route's `owner` takes it: set for a private or semi-global tree whose object is
    /// loaded, so that frame opens as that object's tree.
    pub owner: Option<String>,
    pub node: u16,
    /// The node's 0-based line in the tree's disassembled `.sasm`.
    pub line: Option<u32>,
}

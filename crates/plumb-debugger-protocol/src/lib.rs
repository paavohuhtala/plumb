//! What the debugger plugin and its clients say over the control channel
//! (`docs/debugger.md#control-channel`): one JSON request and one JSON reply per line on the
//! named pipe `\\.\pipe\plumb-game-<process ID>`.
//!
//! The crate holds only the messages the debugger's own requests use (errors and history) and a
//! blocking [`Client`]; it has no dependencies beyond serde, so the 32-bit plugin and the daemon
//! build it alike. The older requests (state, cheats, tests, screenshots) are still JSON values in
//! the CLI.

mod client;

pub use client::{Client, Error, running_pipes};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// The pipe name's prefix; the game's process ID follows.
pub const PIPE_PREFIX: &str = "plumb-game-";

/// The most frames a snapshot keeps, top first.
pub const MAX_FRAMES: usize = 64;

/// A request the plugin serves: sent as its fields with `"cmd": COMMAND`.
pub trait Request: Serialize {
    const COMMAND: &'static str;
    type Reply: DeserializeOwned;
}

/// `{"cmd":"errors", …}`: the VM errors the plugin has kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorsRequest {
    /// The first error to return: the `next` of an earlier reply, or 0 for all that are kept.
    #[serde(default)]
    pub since: u64,
    /// The most errors to return; the newest of those since `since`.
    #[serde(default = "default_limit")]
    pub limit: u8,
    /// The most history steps to keep with each error, newest last.
    #[serde(default = "default_history")]
    pub history: u16,
}

fn default_limit() -> u8 {
    8
}

fn default_history() -> u16 {
    64
}

impl Default for ErrorsRequest {
    fn default() -> Self {
        ErrorsRequest {
            since: 0,
            limit: default_limit(),
            history: default_history(),
        }
    }
}

impl Request for ErrorsRequest {
    const COMMAND: &'static str = "errors";
    type Reply = ErrorsReply;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorsReply {
    /// The sequence number the next error gets: the `since` for the next request.
    pub next: u64,
    /// The errors since the request's `since`, oldest first.
    pub errors: Vec<ErrorSnapshot>,
    /// How many errors from `since` on aren't in `errors`: dropped from the plugin's store, or
    /// older than the request's `limit` newest.
    pub dropped: u64,
}

/// `{"cmd":"debug","history":N}`: sets how many steps of history the plugin keeps per thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugRequest {
    /// Entries per thread, rounded up to a power of two and capped at 4096; 0 turns history off.
    pub history: u16,
}

impl Request for DebugRequest {
    const COMMAND: &'static str = "debug";
    type Reply = DebugReply;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugReply {
    /// The entries per thread now in effect.
    pub history: u16,
}

/// A VM error and the state of the thread that raised it, as it was at the throw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorSnapshot {
    /// Counts errors from 0 over the plugin's session.
    pub seq: u64,
    /// The error code.
    pub code: u16,
    /// How many more times the same error (code, thread, tree, node) followed at once.
    pub repeats: u32,
    /// When the error was thrown, in milliseconds since the Unix epoch.
    pub at_ms: u64,
    /// The game state ID.
    pub game_state: u32,
    /// Whether an in-game test was running.
    pub in_test: bool,
    /// The VM thread's address, which tells threads apart.
    pub thread: u32,
    /// The number of frames on the thread, which can exceed `frames`.
    pub depth: u32,
    /// The thread's iteration counter.
    pub iterations: u32,
    pub temps: [u16; 8],
    /// The thread's frames, top first, at most [`MAX_FRAMES`].
    pub frames: Vec<FrameSnapshot>,
    /// Whether `frames` stops short of `depth`: the cap, or a frame that couldn't be read.
    pub frames_truncated: bool,
    /// The steps the thread ran up to the throw, oldest first; empty with history off.
    pub history: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameSnapshot {
    /// The tree ID, without the flag bit.
    pub tree: u16,
    /// The tree ID's bit 15.
    pub tree_flag: bool,
    /// The node index being run, or an exit (`0xFFFD` true, `0xFFFE` false).
    pub node: u16,
    /// The frame's primitive state word.
    pub state: u32,
    pub stack_object: u16,
    /// The frame's three object IDs; the first is Me.
    pub objects: [u16; 3],
    /// The GUID of the object definition whose tree table the frame runs in, when known.
    pub owner_guid: Option<u32>,
    pub params: Vec<u16>,
    pub locals: Vec<u16>,
}

/// One node a thread ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub tree: u16,
    pub node: u16,
    /// The thread's frame count when the node ran.
    pub depth: u8,
    pub outcome: StepOutcome,
    /// The node's boolean result, when the step recorded one.
    pub result: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepOutcome {
    /// The node finished and the thread goes on.
    Done,
    /// The node yielded: it runs again next tick.
    Yielded,
    /// A primitive returned an invalid result.
    Invalid,
    /// The node threw a VM error, or hadn't returned when the history was read.
    Error,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> ErrorSnapshot {
        ErrorSnapshot {
            seq: 3,
            code: 38,
            repeats: 2,
            at_ms: 1_700_000_000_000,
            game_state: 3,
            in_test: true,
            thread: 0x1d0d_a008,
            depth: 2,
            iterations: 17,
            temps: [7, 9, 0, 0, 0, 0, 0, 0],
            frames: vec![FrameSnapshot {
                tree: 0x0F21,
                tree_flag: false,
                node: 2,
                state: 0,
                stack_object: 0,
                objects: [145, 145, 4],
                owner_guid: Some(0x50C2_FC01),
                params: vec![11, 22],
                locals: vec![3],
            }],
            frames_truncated: true,
            history: vec![
                Step {
                    tree: 0x0F20,
                    node: 1,
                    depth: 1,
                    outcome: StepOutcome::Done,
                    result: Some(false),
                },
                Step {
                    tree: 0x0F21,
                    node: 2,
                    depth: 2,
                    outcome: StepOutcome::Error,
                    result: None,
                },
            ],
        }
    }

    #[test]
    fn replies_round_trip() {
        let reply = ErrorsReply {
            next: 4,
            errors: vec![snapshot()],
            dropped: 1,
        };
        let text = serde_json::to_string(&reply).unwrap();
        assert!(!text.contains('\n'));
        assert_eq!(serde_json::from_str::<ErrorsReply>(&text).unwrap(), reply);
        // The plugin adds `ok` to every reply; the client ignores it.
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value["ok"] = true.into();
        assert_eq!(serde_json::from_value::<ErrorsReply>(value).unwrap(), reply);
    }

    #[test]
    fn outcomes_are_snake_case_words() {
        let step = serde_json::to_value(snapshot().history[1]).unwrap();
        assert_eq!(step["outcome"], "error");
        assert_eq!(step["result"], serde_json::Value::Null);
    }

    #[test]
    fn requests_have_defaults() {
        let request: ErrorsRequest = serde_json::from_str(r#"{"cmd":"errors"}"#).unwrap();
        assert_eq!(request, ErrorsRequest::default());
        assert_eq!((request.since, request.limit, request.history), (0, 8, 64));
        let request: ErrorsRequest = serde_json::from_str(r#"{"cmd":"errors","since":5,"history":0}"#).unwrap();
        assert_eq!((request.since, request.limit, request.history), (5, 8, 0));
    }

    #[test]
    fn requests_name_their_command() {
        assert_eq!(ErrorsRequest::COMMAND, "errors");
        assert_eq!(DebugRequest::COMMAND, "debug");
        assert_eq!(
            client::encode(&DebugRequest { history: 256 }),
            "{\"cmd\":\"debug\",\"history\":256}\n"
        );
    }
}

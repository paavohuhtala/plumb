//! The plugin's store of VM error snapshots: the last [`CAPACITY`] errors of the session, which
//! clients read with a cursor. The plugin is the session's store; the daemon keeps nothing.
//! Host-testable.
//!
//! An error that repeats at once (same code, thread and top frame's tree and node as the newest
//! one) doesn't add a snapshot: it counts in the newest one's `repeats`, so a node the game's
//! error dialog reruns 19 times is one snapshot with 18 repeats.

use std::collections::VecDeque;
use std::sync::Mutex;

use plumb_debugger_protocol::{ErrorSnapshot, ErrorsReply};

/// How many snapshots are kept.
pub const CAPACITY: usize = 32;

/// The most history steps kept with a snapshot.
pub const KEPT_HISTORY: usize = 1024;

/// The errors of this session. The exception handler and the control threads share it; each holds
/// the lock only to push, count or clone.
pub static STORE: Mutex<Store> = Mutex::new(Store::new());

pub struct Store {
    /// The sequence number of the next snapshot.
    next: u64,
    errors: VecDeque<ErrorSnapshot>,
}

impl Store {
    pub const fn new() -> Store {
        Store {
            next: 0,
            errors: VecDeque::new(),
        }
    }

    /// Counts an error as a repeat of the newest snapshot, if it is one: the same code on the same
    /// thread at the same top frame (`top` is its tree and node).
    pub fn note_repeat(&mut self, code: u16, thread: u32, top: Option<(u16, u16)>) -> bool {
        let Some(newest) = self.errors.back_mut() else {
            return false;
        };
        let newest_top = newest.frames.first().map(|f| (f.tree, f.node));
        if newest.code != code || newest.thread != thread || newest_top != top {
            return false;
        }
        newest.repeats = newest.repeats.saturating_add(1);
        true
    }

    /// Keeps a snapshot, giving it the next sequence number and dropping the oldest at capacity.
    pub fn push(&mut self, mut snapshot: ErrorSnapshot) {
        snapshot.seq = self.next;
        self.next += 1;
        if self.errors.len() == CAPACITY {
            self.errors.pop_front();
        }
        self.errors.push_back(snapshot);
    }

    /// The newest `limit` snapshots numbered `since` or later, oldest first, each with at most
    /// `history` steps (the newest ones).
    pub fn reply(&self, since: u64, limit: usize, history: usize) -> ErrorsReply {
        let since = since.min(self.next);
        let wanted: Vec<&ErrorSnapshot> = self.errors.iter().filter(|e| e.seq >= since).collect();
        let kept = &wanted[wanted.len().saturating_sub(limit)..];
        let errors: Vec<ErrorSnapshot> = kept
            .iter()
            .map(|&error| {
                let mut error = error.clone();
                error.history.drain(..error.history.len().saturating_sub(history));
                error
            })
            .collect();
        ErrorsReply {
            next: self.next,
            dropped: self.next - since - errors.len() as u64,
            errors,
        }
    }
}

#[cfg(test)]
mod tests {
    use plumb_debugger_protocol::{FrameSnapshot, Step, StepOutcome};

    use super::*;

    fn error(code: u16, thread: u32, tree: u16, node: u16, steps: u16) -> ErrorSnapshot {
        ErrorSnapshot {
            seq: 99,
            code,
            repeats: 0,
            at_ms: 0,
            game_state: 0,
            in_test: false,
            thread,
            depth: 1,
            iterations: 0,
            temps: [0; 8],
            frames: vec![FrameSnapshot {
                tree,
                tree_flag: false,
                node,
                state: 0,
                stack_object: 0,
                objects: [0; 3],
                owner_guid: None,
                params: Vec::new(),
                locals: Vec::new(),
            }],
            frames_truncated: false,
            history: (0..steps)
                .map(|node| Step {
                    tree,
                    node,
                    depth: 1,
                    outcome: StepOutcome::Done,
                    result: None,
                })
                .collect(),
        }
    }

    fn seqs(reply: &ErrorsReply) -> Vec<u64> {
        reply.errors.iter().map(|e| e.seq).collect()
    }

    #[test]
    fn snapshots_are_numbered_from_zero() {
        let mut store = Store::new();
        assert_eq!(
            store.reply(0, 8, 64),
            ErrorsReply {
                next: 0,
                errors: vec![],
                dropped: 0
            }
        );
        store.push(error(38, 1, 0x0F21, 2, 0));
        store.push(error(2, 1, 0x0F05, 1, 0));
        let reply = store.reply(0, 8, 64);
        assert_eq!((reply.next, reply.dropped), (2, 0));
        assert_eq!(seqs(&reply), [0, 1]);
        assert_eq!(reply.errors[1].code, 2);
    }

    #[test]
    fn a_cursor_returns_only_what_is_new() {
        let mut store = Store::new();
        store.push(error(38, 1, 1, 1, 0));
        let first = store.reply(0, 8, 64);
        store.push(error(2, 1, 1, 2, 0));
        let second = store.reply(first.next, 8, 64);
        assert_eq!(seqs(&second), [1]);
        assert_eq!(second.next, 2);
        // Nothing new: an empty reply with the same cursor.
        let third = store.reply(second.next, 8, 64);
        assert!(third.errors.is_empty());
        assert_eq!((third.next, third.dropped), (2, 0));
        // A cursor from the future is the end.
        assert_eq!(store.reply(50, 8, 64).errors.len(), 0);
        assert_eq!(store.reply(50, 8, 64).dropped, 0);
    }

    #[test]
    fn the_limit_keeps_the_newest_and_counts_the_rest_as_dropped() {
        let mut store = Store::new();
        for i in 0..5 {
            store.push(error(38, 1, 1, i, 0));
        }
        let reply = store.reply(0, 2, 64);
        assert_eq!(seqs(&reply), [3, 4]);
        assert_eq!(reply.dropped, 3);
    }

    #[test]
    fn the_oldest_fall_out_at_capacity() {
        let mut store = Store::new();
        for i in 0..CAPACITY as u16 + 3 {
            store.push(error(38, 1, 1, i, 0));
        }
        let reply = store.reply(0, 255, 64);
        assert_eq!(reply.errors.len(), CAPACITY);
        assert_eq!(reply.errors[0].seq, 3);
        assert_eq!(reply.next, CAPACITY as u64 + 3);
        assert_eq!(reply.dropped, 3);
    }

    #[test]
    fn a_repeat_counts_in_the_newest_snapshot() {
        let mut store = Store::new();
        assert!(!store.note_repeat(38, 1, Some((0x0F21, 2))), "nothing to repeat yet");
        store.push(error(38, 1, 0x0F21, 2, 0));
        for _ in 0..3 {
            assert!(store.note_repeat(38, 1, Some((0x0F21, 2))));
        }
        let reply = store.reply(0, 8, 64);
        assert_eq!(reply.errors.len(), 1);
        assert_eq!(reply.errors[0].repeats, 3);
        // The cursor counts snapshots, not repeats.
        assert_eq!(reply.next, 1);
    }

    #[test]
    fn a_different_error_is_not_a_repeat() {
        let mut store = Store::new();
        store.push(error(38, 1, 0x0F21, 2, 0));
        assert!(!store.note_repeat(2, 1, Some((0x0F21, 2))), "code");
        assert!(!store.note_repeat(38, 2, Some((0x0F21, 2))), "thread");
        assert!(!store.note_repeat(38, 1, Some((0x0F21, 3))), "node");
        assert!(!store.note_repeat(38, 1, Some((0x0F22, 2))), "tree");
        assert!(!store.note_repeat(38, 1, None), "no top frame");
        // Only the newest counts: after another error, the old one no longer merges.
        store.push(error(2, 1, 0x0F05, 1, 0));
        assert!(!store.note_repeat(38, 1, Some((0x0F21, 2))));
    }

    #[test]
    fn replies_trim_history_to_the_newest_steps() {
        let mut store = Store::new();
        store.push(error(38, 1, 1, 9, 10));
        let reply = store.reply(0, 8, 3);
        let nodes: Vec<u16> = reply.errors[0].history.iter().map(|s| s.node).collect();
        assert_eq!(nodes, [7, 8, 9]);
        assert!(store.reply(0, 8, 0).errors[0].history.is_empty());
        // The stored snapshot is untouched.
        assert_eq!(store.reply(0, 8, 64).errors[0].history.len(), 10);
        assert_eq!(store.reply(0, 8, 1000).errors[0].history.len(), 10);
    }
}

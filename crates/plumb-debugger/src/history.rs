//! Execution history: the last nodes each VM thread ran, in a ring per thread, for the stack
//! snapshot of a VM error ([`crate::snapshot`]). Host-testable: it knows nothing of the game.
//!
//! The step hook calls [`Shared::record`] before a node runs and [`Shared::complete`] with the
//! node's outcome after it returns. A node that throws never completes, so its entry stays
//! [`StepOutcome::Error`], which marks the throwing node (and any node still running further up a
//! synchronous run's stack).
//!
//! 256 slots, each the ring of one thread, found by open addressing on the thread's address within
//! a short window. A thread that finds its window full takes over a slot round-robin, so a lot with
//! more active threads than slots keeps the recent ones. A one-entry cache of the last thread's
//! slot saves the probe, since a thread runs many nodes in a row.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use plumb_debugger_protocol::{Step, StepOutcome};

/// How many threads have a ring.
pub const SLOTS: usize = 256;
/// How many slots from its hash a thread may live in.
const PROBE: usize = 16;

/// A ring entry, 8 bytes.
#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Entry {
    tree: u16,
    node: u16,
    depth: u8,
    outcome: u8,
    result: u8,
    _pad: u8,
}

// `outcome`: pending is the zero a fresh entry has, and reads back as an error.
const PENDING: u8 = 0;
const DONE: u8 = 1;
const YIELDED: u8 = 2;
const INVALID: u8 = 3;
// `result`.
const NO_RESULT: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;

impl Entry {
    fn step(self) -> Step {
        Step {
            tree: self.tree,
            node: self.node,
            depth: self.depth,
            outcome: match self.outcome {
                DONE => StepOutcome::Done,
                YIELDED => StepOutcome::Yielded,
                INVALID => StepOutcome::Invalid,
                _ => StepOutcome::Error,
            },
            result: match self.result {
                FALSE => Some(false),
                TRUE => Some(true),
                _ => None,
            },
        }
    }
}

struct Slot {
    /// The thread whose ring this is; 0 for none.
    thread: usize,
    /// The sequence number of the next entry; wraps.
    seq: u32,
    /// How many entries the ring holds, at most its size.
    len: u32,
    /// Changes whenever the slot changes hands or is cleared, so a ticket for the old use is void.
    generation: u32,
}

/// What [`History::record`] returns for [`History::complete`]: which entry to finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket {
    slot: usize,
    seq: u32,
    generation: u32,
}

pub struct History {
    slots: Vec<Slot>,
    /// Entries per ring, a power of two.
    entries: usize,
    /// Every ring, one after the other.
    rings: Vec<Entry>,
    /// The slot the last recorded thread had.
    last: (usize, usize),
    /// Where the next takeover starts counting in a full window.
    victim: usize,
}

impl History {
    /// `slots` rings of `entries` (a power of two) each.
    pub fn new(slots: usize, entries: usize) -> History {
        assert!(slots > 0 && entries.is_power_of_two());
        History {
            slots: (0..slots)
                .map(|_| Slot {
                    thread: 0,
                    seq: 0,
                    len: 0,
                    generation: 0,
                })
                .collect(),
            entries,
            rings: vec![Entry::default(); slots * entries],
            last: (0, 0),
            victim: 0,
        }
    }

    fn window(&self, thread: usize) -> impl Iterator<Item = usize> + use<> {
        let slots = self.slots.len();
        let start = ((thread as u32 >> 2).wrapping_mul(0x9E37_79B1) >> 16) as usize % slots;
        (0..PROBE.min(slots)).map(move |i| (start + i) % slots)
    }

    fn find(&self, thread: usize) -> Option<usize> {
        let (last_thread, last_slot) = self.last;
        if last_thread == thread && self.slots[last_slot].thread == thread {
            return Some(last_slot);
        }
        self.window(thread).find(|&slot| self.slots[slot].thread == thread)
    }

    /// The thread's slot: the one it has, an empty one, or one taken over from another thread.
    fn claim(&mut self, thread: usize) -> usize {
        if let Some(slot) = self.find(thread) {
            self.last = (thread, slot);
            return slot;
        }
        let window: Vec<usize> = self.window(thread).collect();
        let slot = window
            .iter()
            .copied()
            .find(|&slot| self.slots[slot].thread == 0)
            .unwrap_or_else(|| {
                self.victim = self.victim.wrapping_add(1);
                window[self.victim % window.len()]
            });
        let state = &mut self.slots[slot];
        state.thread = thread;
        state.seq = 0;
        state.len = 0;
        state.generation = state.generation.wrapping_add(1);
        self.last = (thread, slot);
        slot
    }

    /// Notes that `thread` starts node `node` of `tree` at frame depth `depth`.
    pub fn record(&mut self, thread: usize, tree: u16, node: u16, depth: u32) -> Option<Ticket> {
        if thread == 0 {
            return None;
        }
        let slot = self.claim(thread);
        let state = &mut self.slots[slot];
        let seq = state.seq;
        state.seq = seq.wrapping_add(1);
        state.len = (state.len + 1).min(self.entries as u32);
        let index = slot * self.entries + (seq as usize & (self.entries - 1));
        self.rings[index] = Entry {
            tree,
            node,
            depth: depth.min(u8::MAX as u32) as u8,
            outcome: PENDING,
            result: NO_RESULT,
            _pad: 0,
        };
        Some(Ticket {
            slot,
            seq,
            generation: state.generation,
        })
    }

    /// Finishes the entry a ticket stands for, unless its ring has since been cleared, taken over
    /// or wrapped past it. `StepOutcome::Error` leaves the entry pending.
    pub fn complete(&mut self, ticket: Ticket, outcome: StepOutcome, result: Option<bool>) {
        let state = &self.slots[ticket.slot];
        if state.generation != ticket.generation || state.seq.wrapping_sub(ticket.seq) as usize > self.entries {
            return;
        }
        let index = ticket.slot * self.entries + (ticket.seq as usize & (self.entries - 1));
        let entry = &mut self.rings[index];
        entry.outcome = match outcome {
            StepOutcome::Done => DONE,
            StepOutcome::Yielded => YIELDED,
            StepOutcome::Invalid => INVALID,
            StepOutcome::Error => PENDING,
        };
        entry.result = match result {
            None => NO_RESULT,
            Some(false) => FALSE,
            Some(true) => TRUE,
        };
    }

    /// The last at most `max` steps of `thread`, oldest first.
    pub fn snapshot(&self, thread: usize, max: usize) -> Vec<Step> {
        let Some(slot) = self.find(thread) else {
            return Vec::new();
        };
        let state = &self.slots[slot];
        let count = (state.len as usize).min(max);
        let first = state.seq.wrapping_sub(count as u32);
        (0..count as u32)
            .map(|i| {
                let seq = first.wrapping_add(i) as usize & (self.entries - 1);
                self.rings[slot * self.entries + seq].step()
            })
            .collect()
    }

    /// Forgets every thread; tickets taken before are void.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            slot.thread = 0;
            slot.seq = 0;
            slot.len = 0;
            slot.generation = slot.generation.wrapping_add(1);
        }
        self.last = (0, 0);
    }
}

/// The plugin's one history, shared by the hooks. The step hook only ever tries it: a call that
/// finds it busy (another thread resizing it) does nothing, and the node runs unrecorded.
pub struct Shared {
    /// Entries per thread; 0 while history is off. Read first on every node.
    entries: AtomicU32,
    busy: AtomicBool,
    history: UnsafeCell<Option<History>>,
}

// SAFETY: `history` is only touched while `busy` is held, which `with` takes and releases around
// each access, so there is never more than one reference to it.
unsafe impl Sync for Shared {}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    pub const fn new() -> Shared {
        Shared {
            entries: AtomicU32::new(0),
            busy: AtomicBool::new(false),
            history: UnsafeCell::new(None),
        }
    }

    /// Entries per thread now; 0 is off.
    pub fn entries(&self) -> u32 {
        self.entries.load(Ordering::Relaxed)
    }

    /// Runs `f` on the history if it is on and not in use.
    fn with<T>(&self, f: impl FnOnce(&mut History) -> T) -> Option<T> {
        if self.entries() == 0 || self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        // SAFETY: see the `Sync` impl.
        let result = unsafe { (*self.history.get()).as_mut().map(f) };
        self.busy.store(false, Ordering::Release);
        result
    }

    /// Turns history on with `entries` per thread (a power of two), or off with 0, dropping what
    /// was kept. Waits for a call in progress.
    pub fn configure(&self, entries: u32) {
        while self.busy.swap(true, Ordering::Acquire) {
            std::thread::yield_now();
        }
        // SAFETY: see the `Sync` impl.
        unsafe {
            *self.history.get() = (entries > 0).then(|| History::new(SLOTS, entries as usize));
        }
        self.entries.store(entries, Ordering::Relaxed);
        self.busy.store(false, Ordering::Release);
    }

    pub fn record(&self, thread: usize, tree: u16, node: u16, depth: u32) -> Option<Ticket> {
        self.with(|history| history.record(thread, tree, node, depth)).flatten()
    }

    pub fn complete(&self, ticket: Ticket, outcome: StepOutcome, result: Option<bool>) {
        self.with(|history| history.complete(ticket, outcome, result));
    }

    pub fn snapshot(&self, thread: usize, max: usize) -> Vec<Step> {
        self.with(|history| history.snapshot(thread, max)).unwrap_or_default()
    }

    pub fn clear(&self) {
        self.with(History::clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: usize = 0x1000;
    const B: usize = 0x2000;

    fn run(history: &mut History, thread: usize, node: u16) {
        let ticket = history.record(thread, 0x0F20, node, 1).unwrap();
        history.complete(ticket, StepOutcome::Done, None);
    }

    fn nodes(steps: &[Step]) -> Vec<u16> {
        steps.iter().map(|s| s.node).collect()
    }

    #[test]
    fn keeps_the_last_entries_oldest_first() {
        let mut history = History::new(4, 4);
        assert!(history.snapshot(A, 10).is_empty());
        for node in 0..3 {
            run(&mut history, A, node);
        }
        assert_eq!(nodes(&history.snapshot(A, 10)), [0, 1, 2]);
        assert_eq!(nodes(&history.snapshot(A, 2)), [1, 2]);
    }

    #[test]
    fn the_ring_wraps() {
        let mut history = History::new(4, 4);
        for node in 0..11 {
            run(&mut history, A, node);
        }
        assert_eq!(nodes(&history.snapshot(A, 100)), [7, 8, 9, 10]);
        assert_eq!(nodes(&history.snapshot(A, 1)), [10]);
    }

    #[test]
    fn the_sequence_number_wraps() {
        let mut history = History::new(4, 4);
        let slot = history.claim(A);
        history.slots[slot].seq = u32::MAX - 1;
        for node in 0..5 {
            run(&mut history, A, node);
        }
        // seq went u32::MAX - 1, u32::MAX, 0, 1, 2; the ring of 4 holds the last four.
        assert_eq!(nodes(&history.snapshot(A, 100)), [1, 2, 3, 4]);
    }

    #[test]
    fn an_entry_that_never_completes_is_the_error() {
        let mut history = History::new(4, 8);
        run(&mut history, A, 0);
        let ticket = history.record(A, 0x0F21, 2, 2).unwrap();
        let steps = history.snapshot(A, 10);
        assert_eq!(steps[0].outcome, StepOutcome::Done);
        assert_eq!(steps[1].outcome, StepOutcome::Error);
        assert_eq!((steps[1].tree, steps[1].node, steps[1].depth), (0x0F21, 2, 2));
        // Completing with Error leaves it pending too.
        history.complete(ticket, StepOutcome::Error, None);
        assert_eq!(history.snapshot(A, 10)[1].outcome, StepOutcome::Error);
    }

    #[test]
    fn outcomes_and_results_are_kept() {
        let mut history = History::new(4, 8);
        for (outcome, result) in [
            (StepOutcome::Done, Some(true)),
            (StepOutcome::Yielded, None),
            (StepOutcome::Invalid, Some(false)),
        ] {
            let ticket = history.record(A, 1, 2, 3).unwrap();
            history.complete(ticket, outcome, result);
        }
        let steps = history.snapshot(A, 10);
        let seen: Vec<_> = steps.iter().map(|s| (s.outcome, s.result)).collect();
        assert_eq!(
            seen,
            [
                (StepOutcome::Done, Some(true)),
                (StepOutcome::Yielded, None),
                (StepOutcome::Invalid, Some(false))
            ]
        );
    }

    #[test]
    fn nested_runs_complete_their_own_entries() {
        let mut history = History::new(4, 8);
        // A node starts a synchronous run on the same thread, whose nodes run and complete before
        // the outer node returns.
        let outer = history.record(A, 1, 0, 1).unwrap();
        let inner1 = history.record(A, 2, 0, 2).unwrap();
        history.complete(inner1, StepOutcome::Done, Some(true));
        let inner2 = history.record(A, 2, 1, 2).unwrap();
        history.complete(inner2, StepOutcome::Done, Some(false));
        history.complete(outer, StepOutcome::Done, Some(true));
        let steps = history.snapshot(A, 10);
        let seen: Vec<_> = steps.iter().map(|s| (s.tree, s.node, s.outcome, s.result)).collect();
        assert_eq!(
            seen,
            [
                (1, 0, StepOutcome::Done, Some(true)),
                (2, 0, StepOutcome::Done, Some(true)),
                (2, 1, StepOutcome::Done, Some(false)),
            ]
        );
    }

    #[test]
    fn an_outer_ticket_wrapped_past_is_ignored() {
        let mut history = History::new(4, 4);
        let outer = history.record(A, 1, 99, 1).unwrap();
        for node in 0..4 {
            run(&mut history, A, node);
        }
        // The outer entry's place now holds node 3's successor; completing must not touch it.
        let before = history.snapshot(A, 10);
        history.complete(outer, StepOutcome::Done, Some(true));
        assert_eq!(history.snapshot(A, 10).len(), before.len());
        assert_eq!(history.snapshot(A, 10), before);
        // One more and the outer entry is the oldest still held: it completes.
        let mut history = History::new(4, 4);
        let outer = history.record(A, 1, 99, 1).unwrap();
        for node in 0..3 {
            run(&mut history, A, node);
        }
        history.complete(outer, StepOutcome::Done, Some(true));
        let steps = history.snapshot(A, 10);
        assert_eq!((steps[0].node, steps[0].outcome), (99, StepOutcome::Done));
    }

    #[test]
    fn clearing_voids_tickets() {
        let mut history = History::new(4, 4);
        let ticket = history.record(A, 1, 0, 1).unwrap();
        history.clear();
        assert!(history.snapshot(A, 10).is_empty());
        history.complete(ticket, StepOutcome::Done, Some(true));
        assert!(history.snapshot(A, 10).is_empty());
        run(&mut history, A, 5);
        assert_eq!(history.snapshot(A, 10)[0].result, None);
        // The stale ticket still can't reach the new entry.
        history.complete(ticket, StepOutcome::Yielded, Some(true));
        assert_eq!(history.snapshot(A, 10)[0].outcome, StepOutcome::Done);
    }

    #[test]
    fn threads_have_rings_of_their_own() {
        let mut history = History::new(4, 4);
        run(&mut history, A, 1);
        run(&mut history, B, 10);
        run(&mut history, A, 2);
        assert_eq!(nodes(&history.snapshot(A, 10)), [1, 2]);
        assert_eq!(nodes(&history.snapshot(B, 10)), [10]);
    }

    #[test]
    fn a_full_window_gives_slots_up_round_robin() {
        let mut history = History::new(2, 4);
        let (a, b, c) = (0x1000, 0x2000, 0x3000);
        run(&mut history, a, 1);
        run(&mut history, b, 2);
        // Two slots, both taken: c takes one over and starts empty.
        let ticket = history.record(c, 7, 3, 1).unwrap();
        history.complete(ticket, StepOutcome::Done, None);
        assert_eq!(nodes(&history.snapshot(c, 10)), [3]);
        let kept = [a, b].iter().filter(|&&t| !history.snapshot(t, 10).is_empty()).count();
        assert_eq!(kept, 1, "one of the older threads lost its slot");
    }

    #[test]
    fn a_ticket_for_a_taken_over_slot_is_void() {
        let mut history = History::new(1, 4);
        let ticket = history.record(A, 1, 0, 1).unwrap();
        run(&mut history, B, 9);
        history.complete(ticket, StepOutcome::Done, Some(true));
        let steps = history.snapshot(B, 10);
        assert_eq!(steps.len(), 1);
        assert_eq!((steps[0].node, steps[0].result), (9, None));
        assert!(history.snapshot(A, 10).is_empty());
    }

    #[test]
    fn the_cached_slot_is_checked() {
        let mut history = History::new(1, 4);
        run(&mut history, A, 1);
        // B takes A's only slot; recording A again can't reuse the cache from before.
        run(&mut history, B, 2);
        run(&mut history, A, 3);
        assert_eq!(nodes(&history.snapshot(A, 10)), [3]);
        assert!(history.snapshot(B, 10).is_empty());
    }

    #[test]
    fn many_threads_find_their_own_rings() {
        let mut history = History::new(SLOTS, 4);
        let threads: Vec<usize> = (0..100).map(|i| 0x1000_0000 + i * 0x1d8).collect();
        for (i, &thread) in threads.iter().enumerate() {
            run(&mut history, thread, i as u16);
        }
        let found = threads
            .iter()
            .enumerate()
            .filter(|&(i, &thread)| nodes(&history.snapshot(thread, 10)) == [i as u16])
            .count();
        // A window can fill by chance, and the thread that arrives to it last takes a slot over.
        assert!(found >= 90, "{found} of 100");
    }

    #[test]
    fn a_zero_thread_is_not_recorded() {
        let mut history = History::new(4, 4);
        assert!(history.record(0, 1, 1, 1).is_none());
    }

    #[test]
    fn the_shared_history_is_off_until_configured() {
        let shared = Shared::new();
        assert_eq!(shared.entries(), 0);
        assert!(shared.record(A, 1, 1, 1).is_none());
        shared.configure(8);
        let ticket = shared.record(A, 1, 1, 1).unwrap();
        shared.complete(ticket, StepOutcome::Done, Some(true));
        assert_eq!(shared.snapshot(A, 10).len(), 1);
        shared.clear();
        assert!(shared.snapshot(A, 10).is_empty());
        shared.configure(0);
        assert!(shared.record(A, 1, 1, 1).is_none());
        assert!(shared.snapshot(A, 10).is_empty());
    }
}

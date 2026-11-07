//! Throttling a flood of log lines, for the VM error handler: a run of identical lines is written
//! once and counted, and at most a budget of lines is written per interval. Lock-free, since the
//! handler runs inside exception dispatch.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const NONE: u64 = u64::MAX;

pub struct Throttle {
    budget: u32,
    last: AtomicU64,
    repeats: AtomicU32,
    lines: AtomicU32,
    suppressed: AtomicU32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Write the line, after noting that the previous one repeated this many more times.
    Write {
        previous_repeats: u32,
    },
    Skip,
}

/// What an interval left unwritten.
#[derive(Debug, PartialEq, Eq, Default)]
pub struct Summary {
    /// Lines over the budget.
    pub suppressed: u32,
    /// Repeats of the last line written.
    pub repeats: u32,
}

impl Throttle {
    pub const fn new(budget: u32) -> Self {
        Throttle {
            budget,
            last: AtomicU64::new(NONE),
            repeats: AtomicU32::new(0),
            lines: AtomicU32::new(0),
            suppressed: AtomicU32::new(0),
        }
    }

    /// Whether to write a line identified by `key`.
    pub fn check(&self, key: u64) -> Verdict {
        if self.last.swap(key, Ordering::Relaxed) == key {
            self.repeats.fetch_add(1, Ordering::Relaxed);
            return Verdict::Skip;
        }
        let previous_repeats = self.repeats.swap(0, Ordering::Relaxed);
        if self.lines.fetch_add(1, Ordering::Relaxed) >= self.budget {
            self.suppressed.fetch_add(1, Ordering::Relaxed);
            return Verdict::Skip;
        }
        Verdict::Write { previous_repeats }
    }

    /// Ends an interval: what it left unwritten, and a fresh budget.
    pub fn end_interval(&self) -> Summary {
        self.last.store(NONE, Ordering::Relaxed);
        self.lines.store(0, Ordering::Relaxed);
        Summary {
            suppressed: self.suppressed.swap(0, Ordering::Relaxed),
            repeats: self.repeats.swap(0, Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WRITE: Verdict = Verdict::Write { previous_repeats: 0 };

    #[test]
    fn repeats_are_counted_once() {
        let t = Throttle::new(10);
        assert_eq!(t.check(1), WRITE);
        assert_eq!(t.check(1), Verdict::Skip);
        assert_eq!(t.check(1), Verdict::Skip);
        assert_eq!(t.check(2), Verdict::Write { previous_repeats: 2 });
        assert_eq!(t.check(1), WRITE);
        assert_eq!(t.end_interval(), Summary::default());
    }

    #[test]
    fn the_budget_caps_lines_per_interval() {
        let t = Throttle::new(2);
        assert_eq!(t.check(1), WRITE);
        assert_eq!(t.check(2), WRITE);
        assert_eq!(t.check(3), Verdict::Skip);
        assert_eq!(t.check(4), Verdict::Skip);
        assert_eq!(t.check(4), Verdict::Skip);
        assert_eq!(
            t.end_interval(),
            Summary {
                suppressed: 2,
                repeats: 1
            }
        );
        // A new interval writes again, even the same line.
        assert_eq!(t.check(4), WRITE);
    }
}

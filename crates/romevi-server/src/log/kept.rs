// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The log's newest lines, kept for who follows it from elsewhere than the server's window.
use super::Level;
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// The most lines kept.
pub const MOST_KEPT: usize = 512;
/// The longest message kept, in bytes; the rest of a longer one is left out.
const LONGEST: usize = 4 * 1024;

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its number: each line has one more than the line before.
    pub number: u64,
    /// When, in milliseconds since 1970.
    pub at_ms: u64,
    pub level: Level,
    pub topic: String,
    pub message: String,
}

/// The lines since a follower last asked.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Batch {
    /// How many it missed: more came than are kept.
    pub missed: u64,
    pub entries: Vec<Arc<Entry>>,
}

/// The newest lines, oldest first.
struct Kept {
    lines: VecDeque<Arc<Entry>>,
    /// The number of the next line.
    next: u64,
}

impl Kept {
    const fn new() -> Self {
        Self {
            lines: VecDeque::new(),
            next: 1,
        }
    }

    fn add(&mut self, at_ms: u64, level: Level, (topic, message): (&str, &str)) {
        if self.lines.len() >= MOST_KEPT {
            self.lines.pop_front();
        }
        let message = message.trim_end();
        let mut end = message.len().min(LONGEST);
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        self.lines.push_back(Arc::new(Entry {
            number: self.next,
            at_ms,
            level,
            topic: topic.to_owned(),
            message: message[..end].to_owned(),
        }));
        self.next += 1;
    }

    /// The lines after number `after`.
    fn since(&self, after: u64) -> Batch {
        let entries: Vec<Arc<Entry>> = self
            .lines
            .iter()
            .filter(|line| line.number > after)
            .cloned()
            .collect();
        let first = entries.first().map_or(self.next, |line| line.number);
        Batch {
            missed: first.saturating_sub(after.saturating_add(1)),
            entries,
        }
    }
}

static KEPT: Mutex<Kept> = Mutex::new(Kept::new());
static ADDED: Condvar = Condvar::new();

fn kept() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps a line the console shows.
pub(super) fn add(level: Level, topic: &str, message: &str) {
    let at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        });
    kept().add(at_ms, level, (topic, message));
    ADDED.notify_all();
}

/// Reads the log as it grows.
#[derive(Debug)]
pub struct Follower {
    /// The number of the last line it was given.
    after: u64,
}

/// Follows the log after line `after`; none: every line still kept.
pub fn follow(after: Option<u64>) -> Follower {
    let kept = kept();
    let oldest = kept.lines.front().map_or(kept.next, |line| line.number);
    // A number this run never gave (another run's) begins again with what is kept.
    let after = after
        .filter(|after| *after < kept.next)
        .unwrap_or(oldest - 1);
    Follower { after }
}

impl Follower {
    /// The lines since the last call, waiting at most `wait` for the first; empty when none came.
    pub fn next(&mut self, wait: Duration) -> Batch {
        let after = self.after;
        let (kept, _) = ADDED
            .wait_timeout_while(kept(), wait, |kept| kept.next <= after + 1)
            .unwrap_or_else(PoisonError::into_inner);
        let batch = kept.since(after);
        self.after = kept.next - 1;
        batch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(batch: &Batch) -> Vec<u64> {
        batch.entries.iter().map(|line| line.number).collect()
    }

    #[test]
    fn a_follower_is_told_what_it_missed() {
        let mut kept = Kept::new();
        assert_eq!(kept.since(0), Batch::default());
        for _ in 0..3 {
            kept.add(0, Level::Info, ("server", "line\n"));
        }
        assert_eq!(numbers(&kept.since(1)), [2, 3]);
        assert_eq!(kept.since(1).missed, 0);
        assert_eq!(kept.since(0).entries[0].message, "line");
        for _ in 0..MOST_KEPT {
            kept.add(0, Level::Info, ("server", "line"));
        }
        let late = kept.since(1);
        assert_eq!((late.missed, late.entries.len()), (2, MOST_KEPT));
    }

    #[test]
    fn a_line_without_end_is_cut_between_two_letters() {
        let mut kept = Kept::new();
        kept.add(0, Level::Info, ("script", &"é".repeat(LONGEST)));
        assert_eq!(kept.since(0).entries[0].message.len(), LONGEST);
    }

    #[test]
    fn a_number_of_another_run_begins_with_what_is_kept() {
        add(Level::Info, "server", "a line of this test");
        let mut follower = follow(Some(u64::MAX));
        let batch = follower.next(Duration::ZERO);
        let said = |line: &Arc<Entry>| line.message == "a line of this test";
        assert!(batch.entries.iter().any(said));
        assert_eq!(batch.missed, 0);
    }
}

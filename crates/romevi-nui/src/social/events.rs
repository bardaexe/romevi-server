// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `/events`: the page asks "anything after change `n`?" and is answered when there is, or after
//! a while with the same `n` (a long poll, as the engine lets the host answer a request once).
//! Generic over the request held (`Load`), so its rules are tested without the engine.

use std::time::{Duration, Instant};

/// How long a request is held when nothing changes.
pub const HOLD: Duration = Duration::from_secs(25);
/// The most requests held at once: a page asks one at a time; the oldest is answered past this.
const MAX_HELD: usize = 4;

/// The changes told, and the page's requests waiting for the next.
pub struct Events<Load> {
    changes: u64,
    held: Vec<(Load, u64, Instant)>,
}

impl<Load> Default for Events<Load> {
    fn default() -> Self {
        Self {
            changes: 0,
            held: Vec::new(),
        }
    }
}

impl<Load> Events<Load> {
    /// The launcher's state changed.
    pub fn changed(&mut self) {
        self.changes += 1;
    }

    /// The page asks for what came after change `after`, at `now`.
    pub fn asked(&mut self, load: Load, after: u64, now: Instant) {
        self.held.push((load, after, now));
    }

    /// The requests to answer at `now`, each with the changes told so far: those behind, those
    /// held for [`HOLD`], and the oldest past [`MAX_HELD`].
    pub fn due(&mut self, now: Instant) -> Vec<(Load, u64)> {
        let (changes, mut spare) = (self.changes, self.held.len().saturating_sub(MAX_HELD));
        let mut due = Vec::new();
        for (load, after, since) in std::mem::take(&mut self.held) {
            // One ahead of the count is of a host before this one: it starts over.
            let answered =
                after != changes || now.saturating_duration_since(since) >= HOLD || spare > 0;
            spare = spare.saturating_sub(1);
            if answered {
                due.push((load, changes));
            } else {
                self.held.push((load, after, since));
            }
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_hears_of_a_change_at_once_and_of_none_after_a_while() {
        let start = Instant::now();
        let mut events = Events::default();
        events.asked("first", 0, start);
        assert!(events.due(start).is_empty());
        events.changed();
        assert_eq!(events.due(start), [("first", 1)]);
        // Two changes while the page was not asking: one answer, with both counted.
        events.changed();
        events.changed();
        events.asked("second", 1, start);
        assert_eq!(events.due(start), [("second", 3)]);
        events.asked("third", 3, start);
        assert!(
            events
                .due(start + HOLD - Duration::from_millis(1))
                .is_empty()
        );
        assert_eq!(events.due(start + HOLD), [("third", 3)]);
        assert!(events.due(start + HOLD * 2).is_empty(), "answered once");
    }

    #[test]
    fn a_page_from_before_this_host_and_one_that_asks_too_often_are_answered() {
        let start = Instant::now();
        let mut events = Events::default();
        events.asked(0, 40, start);
        assert_eq!(events.due(start), [(0, 0)]);
        for request in 1..=6 {
            events.asked(request, 0, start);
        }
        assert_eq!(events.due(start), [(1, 0), (2, 0)]);
    }
}

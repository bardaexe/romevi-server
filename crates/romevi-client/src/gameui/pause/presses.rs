// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One press, heard two ways. The accept button reaches our tabs through the menu's own input,
//! and the framework also asks the game for the button each frame, in case a key does not take
//! the menu's way. The same press heard both ways counts once.

use std::time::{Duration, Instant};

/// How a press was heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// The menu's own input.
    Menu,
    /// The game's control, asked each frame.
    Control,
}

/// How long after a press heard one way the other way is the same press.
const SAME_PRESS: Duration = Duration::from_millis(350);

#[derive(Default)]
pub(super) struct Presses {
    last: Option<(Way, Instant)>,
}

impl Presses {
    /// Whether a press heard this way now is a new one.
    pub fn counts(&mut self, way: Way, now: Instant) -> bool {
        let same = self.last.is_some_and(|(before, at)| {
            before != way && now.saturating_duration_since(at) < SAME_PRESS
        });
        if !same {
            self.last = Some((way, now));
        }
        !same
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_heard_both_ways_counts_once() {
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut presses = Presses::default();
        assert!(presses.counts(Way::Menu, at(0)));
        assert!(!presses.counts(Way::Control, at(16)));
        assert!(presses.counts(Way::Menu, at(120)), "a quick second press");
        assert!(!presses.counts(Way::Control, at(130)));
        assert!(presses.counts(Way::Control, at(900)), "only this way");
        assert!(!presses.counts(Way::Menu, at(901)));
    }
}

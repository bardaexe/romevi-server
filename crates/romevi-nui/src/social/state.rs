// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the pictures are of: the open overlay, or the closed one's toasts. The game asks for a
//! state, the page draws for it and says so; only then do the pictures carry it. So the game
//! never shows the overlay's last picture as a toast, nor a toast as the overlay.

use std::time::{Duration, Instant};

use super::{PICTURE_CLOSED, PICTURE_COMPACT, PICTURE_OPEN};

/// A page that has loaded and does not say within this long what it draws is broken: its host ends, and
/// the player reads that and may try again. Long, for a PC whose processor others fill.
const LONGEST_SILENCE: Duration = Duration::from_secs(60);

/// The state wanted, and the one the pictures are of.
#[derive(Debug, Default)]
pub struct State {
    open: bool,
    /// The open overlay is the compact one.
    compact: bool,
    /// Since when the page has been asked for `open` and has not answered.
    asked: Option<Instant>,
    /// What the pictures are of, once the page said it.
    drawn: Option<u32>,
    /// The page draws for another size and has not said so: its pictures are not handed over.
    held: bool,
}

impl State {
    /// The overlay is wanted open or closed, from `now`.
    pub fn want(&mut self, open: bool, now: Instant) {
        if self.open != open {
            self.open = open;
            self.asked = Some(now);
            self.held = self.compact;
        }
    }

    /// The open overlay is wanted compact or full, from `now`. Whether that is new.
    pub fn fold(&mut self, compact: bool, now: Instant) -> bool {
        if self.compact == compact {
            return false;
        }
        self.compact = compact;
        if self.open {
            self.asked = Some(now);
            self.held = true;
        }
        true
    }

    /// Whether the overlay is wanted open.
    pub fn wanted(&self) -> bool {
        self.open
    }

    /// Whether the open overlay is the compact one.
    pub fn compact(&self) -> bool {
        self.compact
    }

    /// Whether its pictures have the compact size: the closed overlay's never do.
    pub fn small(&self) -> bool {
        self.open && self.compact
    }

    /// Whether the page's pictures are to be handed over: not while it lays itself out anew.
    pub fn hands_over(&self) -> bool {
        !self.held
    }

    /// The page says what it draws. An answer to an earlier wish is left. Whether the pictures
    /// are of something else from now on (the next one is made at once).
    pub fn told(&mut self, open: bool) -> bool {
        if open != self.open {
            return false;
        }
        self.asked = None;
        self.held = false;
        let drawn = match (open, self.compact) {
            (false, _) => PICTURE_CLOSED,
            (true, false) => PICTURE_OPEN,
            (true, true) => PICTURE_COMPACT,
        };
        self.drawn.replace(drawn) != Some(drawn)
    }

    /// The page has loaded: its time to answer begins.
    pub fn loaded(&mut self, now: Instant) {
        if self.asked.is_some() {
            self.asked = Some(now);
        }
    }

    /// Whether a loaded page owes an answer for too long. Its pictures are never taken for the open
    /// overlay without it: they may be empty.
    pub fn silent(&self, now: Instant) -> bool {
        self.asked
            .is_some_and(|asked| now.saturating_duration_since(asked) >= LONGEST_SILENCE)
    }

    /// The number the pictures carry (`crate::shm::Shared::set_state`).
    pub fn picture(&self) -> u32 {
        self.drawn.unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_of_a_state_only_once_the_page_draws_for_it() {
        let start = Instant::now();
        let mut state = State::default();
        assert_eq!(state.picture(), 0, "the page has said nothing yet");
        assert!(state.told(false));
        assert_eq!(state.picture(), PICTURE_CLOSED);
        state.want(true, start);
        assert_eq!(state.picture(), PICTURE_CLOSED);
        // What it said before it heard of the wish does not count.
        assert!(!state.told(false));
        assert!(state.told(true));
        assert!(!state.told(true), "said twice, drawn once");
        assert_eq!(state.picture(), PICTURE_OPEN);
        state.want(false, start);
        assert_eq!(state.picture(), PICTURE_OPEN);
        assert!(!state.told(true));
        assert!(state.told(false));
        assert_eq!(state.picture(), PICTURE_CLOSED);
    }

    #[test]
    fn pictures_of_the_old_size_are_not_handed_over_as_the_new_one() {
        let start = Instant::now();
        let mut state = State::default();
        state.told(false);
        assert!(state.fold(true, start) && !state.fold(true, start));
        assert!(state.hands_over(), "closed, both are the same");
        assert!(!state.small());
        state.want(true, start);
        assert!(state.small() && !state.hands_over());
        assert!(state.told(true) && state.hands_over());
        assert_eq!(state.picture(), PICTURE_COMPACT);
        // Unfolded while open: the page says when it draws for the new size.
        state.fold(false, start);
        assert!(!state.small() && !state.hands_over());
        assert_eq!(state.picture(), PICTURE_COMPACT);
        assert!(state.told(true) && state.hands_over());
        assert_eq!(state.picture(), PICTURE_OPEN);
        // The full one needs no other size to open or close.
        state.want(false, start);
        assert!(state.hands_over());
    }

    #[test]
    fn a_page_that_does_not_answer_is_never_taken_for_the_open_overlay() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut state = State::default();
        state.want(true, start);
        // It loads for long on a busy PC: that is no silence.
        state.loaded(at(50));
        assert!(!state.silent(at(100)));
        assert_eq!(state.picture(), 0, "an empty picture ends no opening");
        assert!(state.silent(at(110)));
        assert!(state.told(true) && !state.silent(at(900)));
        assert_eq!(state.picture(), PICTURE_OPEN);
    }
}

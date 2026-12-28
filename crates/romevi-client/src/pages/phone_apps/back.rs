// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What back does in an app of the phone: the page is asked first, and the phone goes home when it
//! has nothing for it, does not answer, or the player holds back. So no page keeps the player in.

use std::time::{Duration, Instant};

/// How long a page has to say that it took a press of back, before the phone goes home anyway.
const ANSWER: Duration = Duration::from_millis(700);
/// Back held for this long goes home, whatever the page says.
const HOLD: Duration = Duration::from_millis(800);

/// What is to be done now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Do {
    /// The page is told of the press.
    Ask,
    /// The app closes.
    Home,
}

/// Back in the open app, from one frame to the next.
#[derive(Debug, Default)]
pub(super) struct Back {
    /// The press the page was told of and did not answer yet.
    asked: Option<Instant>,
    /// Since when the button is held; none too while it is held from before the app opened.
    held: Option<Instant>,
    /// The button was up since the app opened.
    was_up: bool,
}

impl Back {
    /// One frame at `now`: whether back was `pressed`, and whether its button is `down`.
    pub(super) fn step(&mut self, pressed: bool, down: bool, now: Instant) -> Option<Do> {
        let past = |since: Instant, most: Duration| now.saturating_duration_since(since) >= most;
        if down && self.was_up {
            let since = *self.held.get_or_insert(now);
            if past(since, HOLD) {
                return Some(Do::Home);
            }
        } else if !down {
            self.was_up = true;
            self.held = None;
        }
        if self.asked.is_some_and(|asked| past(asked, ANSWER)) {
            return Some(Do::Home);
        }
        if !pressed {
            return None;
        }
        // Pressed again while the page still thinks about the last.
        if self.asked.is_some() {
            return Some(Do::Home);
        }
        self.asked = Some(now);
        Some(Do::Ask)
    }

    /// The page took the press.
    pub(super) fn stays(&mut self) {
        self.asked = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_answers_stays_and_one_that_does_not_goes() {
        let start = Instant::now();
        let mut back = Back::default();
        assert_eq!(back.step(true, false, start), Some(Do::Ask));
        assert_eq!(back.step(false, false, start + ANSWER / 2), None);
        back.stays();
        assert_eq!(back.step(false, false, start + ANSWER * 2), None);
        assert_eq!(back.step(true, false, start + ANSWER * 2), Some(Do::Ask));
        assert_eq!(back.step(false, false, start + ANSWER * 3), Some(Do::Home));
    }

    #[test]
    fn a_second_press_before_the_answer_goes_home() {
        let start = Instant::now();
        let mut back = Back::default();
        assert_eq!(back.step(true, false, start), Some(Do::Ask));
        assert_eq!(back.step(true, false, start), Some(Do::Home));
    }

    #[test]
    fn back_held_goes_home_whatever_the_page_says() {
        let start = Instant::now();
        let mut back = Back::default();
        // Held since before the app opened: not a wish to leave it.
        assert_eq!(back.step(false, true, start), None);
        assert_eq!(back.step(false, true, start + HOLD * 2), None);
        assert_eq!(back.step(false, false, start + HOLD * 2), None);
        let pressed = start + HOLD * 3;
        assert_eq!(back.step(true, true, pressed), Some(Do::Ask));
        back.stays();
        assert_eq!(back.step(false, true, pressed + HOLD / 2), None);
        assert_eq!(back.step(false, true, pressed + HOLD), Some(Do::Home));
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When the overlay is open, and how far down it has come: decided from the player's presses and
//! the clock alone, both given.

use std::time::{Duration, Instant};

/// How long the overlay takes to slide down, or up.
const SLIDE: Duration = Duration::from_millis(250);
/// How long the pad's buttons are held to open or close it.
const PAD_HOLD: Duration = Duration::from_millis(500);
/// How long an opening waits for the overlay's host before it is given up: the launcher may have to start
/// too, and checks the host's file first. On a PC whose processor a runtime's shader compilers filled, that
/// took 11 seconds. A launcher that cannot start it says so much sooner.
const LONGEST_WITHOUT_HOST: Duration = Duration::from_secs(120);
/// How long it waits for the picture of a host that runs: on such a PC the page takes its time, and the
/// player reads meanwhile that it opens and may press the key again to stop it.
const LONGEST_WITH_HOST: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Closed,
    /// Asked for at `since`; its picture has not come. The game goes on meanwhile.
    Opening {
        since: Instant,
    },
    /// Down, or on its way, since then. The input is the overlay's.
    Open {
        since: Instant,
    },
    /// On its way up from `from` of its height.
    Closing {
        since: Instant,
        from: f32,
    },
}

pub(super) struct Rule {
    phase: Phase,
    /// The key was down at the last poll.
    key: bool,
    /// Since when the pad's buttons are held; `None` once they did their work, until let go.
    pad: Option<Instant>,
    pad_held: bool,
}

impl Rule {
    pub(super) const fn new() -> Self {
        Self {
            phase: Phase::Closed,
            key: false,
            pad: None,
            pad_held: false,
        }
    }

    /// One poll: whether the key and the pad's buttons are held. A key's press opens or closes at
    /// once and once, however long it is held; the pad's after [`PAD_HOLD`]. `front`: the game is
    /// in front and nothing of the runtime's own is over it; else a press does nothing.
    pub(super) fn poll(&mut self, key: bool, pad: bool, front: bool, now: Instant) {
        let pressed = key && !self.key;
        self.key = key;
        if pad && !self.pad_held {
            self.pad = Some(now);
        } else if !pad {
            self.pad = None;
        }
        self.pad_held = pad;
        let held = self
            .pad
            .is_some_and(|since| now.saturating_duration_since(since) >= PAD_HOLD);
        if held {
            self.pad = None;
        }
        if front && (pressed || held) {
            self.toggle(now);
        }
    }

    fn toggle(&mut self, now: Instant) {
        match self.phase {
            Phase::Closed | Phase::Closing { .. } => self.phase = Phase::Opening { since: now },
            Phase::Opening { .. } => self.phase = Phase::Closed,
            Phase::Open { .. } => self.close(now),
        }
    }

    /// As a press of the key that opens it; nothing when it is open or opening.
    pub(super) fn open_now(&mut self, now: Instant) {
        if matches!(self.phase, Phase::Closed | Phase::Closing { .. }) {
            self.phase = Phase::Opening { since: now };
        }
    }

    /// The overlay's picture has come: down it slides.
    pub(super) fn ready(&mut self, now: Instant) {
        if self.opening() {
            self.phase = Phase::Open { since: now };
        }
    }

    /// Slide it up again, from where it is; an opening under way is given up.
    pub(super) fn close(&mut self, now: Instant) {
        self.phase = match self.phase {
            Phase::Open { since } => Phase::Closing {
                since: now,
                from: eased(since, now),
            },
            Phase::Opening { .. } => Phase::Closed,
            other => other,
        };
    }

    /// Its host is gone: closed at once, with nothing left to slide.
    pub(super) fn lost(&mut self) {
        self.phase = Phase::Closed;
    }

    /// Asked for and waiting for its picture.
    pub(super) fn opening(&self) -> bool {
        matches!(self.phase, Phase::Opening { .. })
    }

    /// Since when it has been [`Self::opening`].
    pub(super) fn opening_since(&self) -> Option<Instant> {
        match self.phase {
            Phase::Opening { since } => Some(since),
            _ => None,
        }
    }

    /// Whether an opening has waited too long at `now`, for its host or (`host`: it runs) for its
    /// picture: it is given up.
    pub(super) fn gave_up(&mut self, host: bool, now: Instant) -> bool {
        let longest = match host {
            true => LONGEST_WITH_HOST,
            false => LONGEST_WITHOUT_HOST,
        };
        let late = self
            .opening_since()
            .is_some_and(|since| now.saturating_duration_since(since) >= longest);
        if late {
            self.phase = Phase::Closed;
        }
        late
    }

    /// Whether the player's input is the overlay's.
    pub(super) fn open(&self) -> bool {
        matches!(self.phase, Phase::Open { .. })
    }

    /// Whether its host is to draw it: it is asked for, or open.
    pub(super) fn wanted(&self) -> bool {
        self.opening() || self.open()
    }

    /// How much of it is on the screen at `now`, from 0 to 1; none when nothing of it is. A slide
    /// up that is over ends here.
    pub(super) fn share(&mut self, now: Instant) -> Option<f32> {
        match self.phase {
            Phase::Open { since } => Some(eased(since, now)),
            Phase::Closing { since, from } => {
                let left = from * (1.0 - eased(since, now));
                if left <= 0.0 {
                    self.phase = Phase::Closed;
                    return None;
                }
                Some(left)
            }
            Phase::Closed | Phase::Opening { .. } => None,
        }
    }
}

/// How far a slide that began at `since` is at `now`, from 0 to 1: quick first, then settling.
fn eased(since: Instant, now: Instant) -> f32 {
    let gone = now.saturating_duration_since(since).as_secs_f32() / SLIDE.as_secs_f32();
    let left = 1.0 - gone.min(1.0);
    1.0 - left * left * left
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    fn opened(start: Instant) -> Rule {
        let mut rule = Rule::new();
        rule.poll(true, false, true, start);
        rule.ready(start);
        rule.poll(false, false, true, start);
        assert!(rule.open());
        rule
    }

    #[test]
    fn a_press_opens_once_its_picture_is_there_and_the_next_closes() {
        let start = Instant::now();
        let mut rule = Rule::new();
        assert!(!rule.wanted() && rule.share(start).is_none());
        rule.poll(true, false, true, start);
        assert!(rule.opening() && rule.wanted() && !rule.open());
        assert_eq!(rule.share(start), None, "nothing to show yet");
        // Held down: one press.
        rule.poll(true, false, true, at(start, 8));
        assert!(rule.opening());
        rule.ready(at(start, 40));
        assert!(rule.open());
        assert_eq!(rule.share(at(start, 40)), Some(0.0));
        let half = rule.share(at(start, 40 + 125)).unwrap();
        assert!(half > 0.5 && half < 1.0);
        assert_eq!(rule.share(at(start, 40 + 250)), Some(1.0));
        rule.poll(false, false, true, at(start, 300));
        rule.poll(true, false, true, at(start, 400));
        assert!(
            !rule.open() && !rule.wanted(),
            "the game has its input back"
        );
        assert_eq!(rule.share(at(start, 400)), Some(1.0));
        assert!(rule.share(at(start, 500)).is_some_and(|share| share < 0.5));
        assert_eq!(rule.share(at(start, 650)), None);
        assert_eq!(rule.phase, Phase::Closed);
    }

    #[test]
    fn it_slides_up_from_where_it_is_and_opens_again_on_the_way() {
        let start = Instant::now();
        let mut rule = opened(start);
        let reached = rule.share(at(start, 50)).unwrap();
        rule.close(at(start, 50));
        assert_eq!(rule.share(at(start, 50)), Some(reached));
        rule.poll(true, false, true, at(start, 60));
        assert!(rule.opening());
    }

    #[test]
    fn a_second_press_gives_up_an_opening_and_so_does_the_clock() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.poll(true, false, true, start);
        rule.poll(false, false, true, start);
        rule.poll(true, false, true, start);
        assert!(!rule.wanted());
        // Its picture comes after that: nothing opens.
        rule.ready(start);
        assert!(!rule.open());
        rule.poll(false, false, true, start);
        rule.poll(true, false, true, start);
        // A host that runs is waited for much longer than one that never came.
        assert!(!rule.gave_up(false, at(start, 119_999)));
        assert!(!rule.gave_up(true, at(start, 299_999)));
        assert!(rule.gave_up(false, at(start, 120_000)) && !rule.wanted());
        assert!(!rule.gave_up(false, at(start, 150_000)));
    }

    #[test]
    fn the_pad_opens_it_after_half_a_second_and_once() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.poll(false, true, true, start);
        rule.poll(false, true, true, at(start, 499));
        assert!(!rule.wanted());
        rule.poll(false, true, true, at(start, 500));
        assert!(rule.opening());
        rule.ready(at(start, 500));
        // Still held: it does not close again by itself.
        rule.poll(false, true, true, at(start, 5000));
        assert!(rule.open());
        rule.poll(false, false, true, at(start, 5001));
        rule.poll(false, true, true, at(start, 5002));
        rule.poll(false, true, true, at(start, 5502));
        assert!(!rule.open());
        // Let go too soon: nothing.
        let mut rule = Rule::new();
        rule.poll(false, true, true, start);
        rule.poll(false, false, true, at(start, 400));
        rule.poll(false, true, true, at(start, 600));
        assert!(!rule.wanted());
    }

    #[test]
    fn a_press_while_the_game_is_not_in_front_does_nothing_even_after() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.poll(true, false, false, start);
        rule.poll(true, false, true, start);
        assert!(!rule.wanted(), "the same press, seen again in front");
    }

    #[test]
    fn a_host_that_goes_closes_it_at_once() {
        let start = Instant::now();
        let mut rule = opened(start);
        rule.lost();
        assert!(!rule.open() && rule.share(start).is_none());
        // The next press asks for it again.
        rule.poll(true, false, true, start);
        assert!(rule.opening());
    }
}

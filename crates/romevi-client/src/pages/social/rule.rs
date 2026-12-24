// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When the overlay is open, how far down it has come and how much of its page is there: decided
//! from the player's presses and the clock alone, both given.
//!
//! It slides down from the press on, whether its page has a picture or not: until then the
//! framework draws its place ([`super::opening`]), and the page then fades in over that.

use std::time::{Duration, Instant};

/// How long the overlay takes to slide down, or up.
const SLIDE: Duration = Duration::from_millis(250);
/// How long its page takes to fade in over the place the framework drew for it ...
const FADE: Duration = Duration::from_millis(150);
/// ... unless its picture comes this soon after the press: then it is there at once.
const QUICK: Duration = Duration::from_millis(50);
/// How long the pad's buttons are held to open or close it.
const PAD_HOLD: Duration = Duration::from_millis(500);
/// How long an opening waits for the overlay's host before it has failed: the launcher may have to
/// start too, and checks the host's file first. On a PC whose processor a runtime's shader compilers
/// filled, that took 11 seconds. A launcher that cannot start it says so much sooner.
const LONGEST_WITHOUT_HOST: Duration = Duration::from_secs(120);
/// How long it waits for the picture of a host that runs: on such a PC the page takes its time, and
/// the player sees meanwhile that it opens and may stop it.
const LONGEST_WITH_HOST: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Closed,
    /// Asked for at `since`; its picture has not come.
    Opening {
        since: Instant,
    },
    /// It did not open: why is on the screen until the player closes it or tries again.
    Failed {
        since: Instant,
    },
    /// Asked for at `since`, with its page's picture since `ready`.
    Open {
        since: Instant,
        ready: Instant,
    },
    /// On its way up from `from` of its height, with `page` of its page over it.
    Closing {
        since: Instant,
        from: f32,
        page: f32,
    },
}

/// What of it a frame shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    /// How much of it is on the screen, from the top, from 0 to 1.
    pub(super) share: f32,
    /// How much of its page is there, from 0 to 1.
    pub(super) page: f32,
    /// The page is there for long enough that nothing needs to be drawn under it: also when its
    /// first picture was not whole yet as the frame wanted it.
    pub(super) covered: bool,
}

pub(super) struct Rule {
    phase: Phase,
    /// The player wants no motion: it is there, or gone, at once.
    pub(super) still: bool,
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
            still: false,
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
            Phase::Closed | Phase::Closing { .. } | Phase::Failed { .. } => self.open_now(now),
            Phase::Opening { .. } | Phase::Open { .. } => self.close(now),
        }
    }

    /// As a press of the key that opens it, or that tries again after a failure; nothing when it is
    /// open or opening.
    pub(super) fn open_now(&mut self, now: Instant) {
        self.phase = match self.phase {
            Phase::Closed => Phase::Opening { since: now },
            // Down from where it is.
            Phase::Closing { .. } => {
                let share = self.view(now).map_or(0.0, |view| view.share);
                Phase::Opening {
                    since: began(share, now),
                }
            }
            // It is down already.
            Phase::Failed { .. } => Phase::Opening {
                since: began(1.0, now),
            },
            other => other,
        };
    }

    /// The overlay's picture has come. How long that took, once for each opening.
    pub(super) fn ready(&mut self, now: Instant) -> Option<Duration> {
        let Phase::Opening { since } = self.phase else {
            return None;
        };
        self.phase = Phase::Open { since, ready: now };
        Some(now.saturating_duration_since(since))
    }

    /// Slide it up again, from where it is.
    pub(super) fn close(&mut self, now: Instant) {
        if matches!(self.phase, Phase::Closing { .. }) {
            return;
        }
        self.phase = match self.view(now) {
            Some(View { share, page, .. }) if !self.still && share > 0.0 => Phase::Closing {
                since: now,
                from: share,
                page,
            },
            _ => Phase::Closed,
        };
    }

    /// Its host is gone: closed at once, with nothing left to slide.
    pub(super) fn lost(&mut self) {
        self.phase = Phase::Closed;
    }

    /// The opening under way has failed: that stays on the screen.
    pub(super) fn fail(&mut self) {
        if let Phase::Opening { since } = self.phase {
            self.phase = Phase::Failed { since };
        }
    }

    /// Asked for and waiting for its picture.
    pub(super) fn opening(&self) -> bool {
        matches!(self.phase, Phase::Opening { .. })
    }

    pub(super) fn failed(&self) -> bool {
        matches!(self.phase, Phase::Failed { .. })
    }

    /// Since when it is opening, has failed or is open: another moment for each press.
    pub(super) fn since(&self) -> Option<Instant> {
        match self.phase {
            Phase::Opening { since } | Phase::Failed { since } | Phase::Open { since, .. } => {
                Some(since)
            }
            Phase::Closed | Phase::Closing { .. } => None,
        }
    }

    /// Whether an opening has waited too long at `now`, for its host or (`host`: it runs) for its
    /// picture.
    pub(super) fn late(&self, host: bool, now: Instant) -> bool {
        let longest = match host {
            true => LONGEST_WITH_HOST,
            false => LONGEST_WITHOUT_HOST,
        };
        matches!(self.phase, Phase::Opening { since }
            if now.saturating_duration_since(since) >= longest)
    }

    /// Whether its page is there, and has the player's input.
    pub(super) fn open(&self) -> bool {
        matches!(self.phase, Phase::Open { .. })
    }

    /// Whether the player's input is the overlay's: from the press until it closes.
    pub(super) fn has_input(&self) -> bool {
        self.since().is_some()
    }

    /// Whether its host is to draw it: it is asked for, or open.
    pub(super) fn wanted(&self) -> bool {
        self.opening() || self.open()
    }

    /// What of it is on the screen at `now`; none when nothing is. A slide up that is over ends
    /// here.
    pub(super) fn view(&mut self, now: Instant) -> Option<View> {
        let still = self.still;
        let down = |since| if still { 1.0 } else { eased(since, SLIDE, now) };
        match self.phase {
            Phase::Closed => None,
            Phase::Opening { since } | Phase::Failed { since } => Some(View {
                share: down(since),
                page: 0.0,
                covered: false,
            }),
            Phase::Open { since, ready } => {
                let quick = still || ready.saturating_duration_since(since) <= QUICK;
                Some(View {
                    share: down(since),
                    page: if quick { 1.0 } else { eased(ready, FADE, now) },
                    covered: now.saturating_duration_since(ready) >= FADE,
                })
            }
            Phase::Closing { since, from, page } => {
                let share = from * (1.0 - eased(since, SLIDE, now));
                if share <= 0.0 {
                    self.phase = Phase::Closed;
                    return None;
                }
                Some(View {
                    share,
                    page,
                    covered: page >= 1.0,
                })
            }
        }
    }
}

/// How far a move of `length` that began at `since` is at `now`, from 0 to 1: quick first, then
/// settling.
fn eased(since: Instant, length: Duration, now: Instant) -> f32 {
    let gone = now.saturating_duration_since(since).as_secs_f32() / length.as_secs_f32();
    let left = 1.0 - gone.min(1.0);
    1.0 - left * left * left
}

/// When a slide began that is `share` down at `now` ([`eased`], turned around).
fn began(share: f32, now: Instant) -> Instant {
    let gone = 1.0 - (1.0 - share.clamp(0.0, 1.0)).cbrt();
    now.checked_sub(SLIDE.mul_f32(gone)).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    fn share(rule: &mut Rule, now: Instant) -> Option<f32> {
        rule.view(now).map(|view| view.share)
    }

    fn page(rule: &mut Rule, now: Instant) -> f32 {
        rule.view(now).unwrap().page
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
    fn a_press_slides_it_down_at_once_and_the_next_closes() {
        let start = Instant::now();
        let mut rule = Rule::new();
        assert!(!rule.wanted() && rule.view(start).is_none());
        rule.poll(true, false, true, start);
        assert!(rule.opening() && rule.wanted() && rule.has_input() && !rule.open());
        assert_eq!(share(&mut rule, start), Some(0.0));
        // Held down: one press.
        rule.poll(true, false, true, at(start, 8));
        assert!(rule.opening());
        assert_eq!(
            rule.ready(at(start, 40)),
            Some(Duration::from_millis(40)),
            "said once"
        );
        assert!(rule.open() && rule.ready(at(start, 41)).is_none());
        let view = rule.view(at(start, 40)).unwrap();
        assert_eq!(view.page, 1.0, "too soon to fade");
        assert!(!view.covered, "its place stays under it for a moment");
        assert!(rule.view(at(start, 190)).unwrap().covered);
        let half = share(&mut rule, at(start, 125)).unwrap();
        assert!(half > 0.5 && half < 1.0);
        assert_eq!(share(&mut rule, at(start, 250)), Some(1.0));
        rule.poll(false, false, true, at(start, 300));
        rule.poll(true, false, true, at(start, 400));
        assert!(
            !rule.open() && !rule.wanted() && !rule.has_input(),
            "the game has its input back"
        );
        assert_eq!(share(&mut rule, at(start, 400)), Some(1.0));
        assert!(share(&mut rule, at(start, 500)).is_some_and(|share| share < 0.5));
        assert_eq!(share(&mut rule, at(start, 650)), None);
        assert_eq!(rule.phase, Phase::Closed);
    }

    #[test]
    fn a_page_that_comes_later_fades_in_over_its_place() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.poll(true, false, true, start);
        assert_eq!(page(&mut rule, at(start, 2000)), 0.0);
        rule.ready(at(start, 2000));
        assert_eq!(page(&mut rule, at(start, 2000)), 0.0);
        let half = page(&mut rule, at(start, 2075));
        assert!((half - 0.875).abs() < 0.01, "{half}");
        assert_eq!(page(&mut rule, at(start, 2150)), 1.0);
        assert_eq!(share(&mut rule, at(start, 2000)), Some(1.0), "no jump");
    }

    #[test]
    fn it_slides_up_from_where_it_is_and_down_again_on_the_way() {
        let start = Instant::now();
        let mut rule = opened(start);
        let reached = share(&mut rule, at(start, 50)).unwrap();
        rule.close(at(start, 50));
        assert_eq!(share(&mut rule, at(start, 50)), Some(reached));
        let left = share(&mut rule, at(start, 60)).unwrap();
        rule.poll(true, false, true, at(start, 60));
        assert!(rule.opening());
        let again = share(&mut rule, at(start, 60)).unwrap();
        assert!((again - left).abs() < 0.01, "{again}, {left}");
    }

    #[test]
    fn a_second_press_gives_up_an_opening() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.poll(true, false, true, start);
        rule.poll(false, false, true, start);
        rule.poll(true, false, true, at(start, 100));
        assert!(!rule.wanted());
        // Its place slides up, and a picture that comes now opens nothing.
        assert!(
            rule.view(at(start, 150))
                .is_some_and(|view| view.page == 0.0)
        );
        assert!(rule.ready(at(start, 150)).is_none() && !rule.open());
        assert!(rule.view(at(start, 350)).is_none());
    }

    #[test]
    fn a_failure_stays_until_the_player_closes_it_or_tries_again() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.poll(true, false, true, start);
        rule.poll(false, false, true, start);
        // A host that runs is waited for much longer than one that never came.
        assert!(!rule.late(false, at(start, 119_999)));
        assert!(rule.late(false, at(start, 120_000)));
        assert!(!rule.late(true, at(start, 299_999)));
        assert!(rule.late(true, at(start, 300_000)));
        rule.fail();
        assert!(rule.failed() && rule.has_input() && !rule.wanted());
        assert_eq!(share(&mut rule, at(start, 900_000)), Some(1.0));
        rule.poll(true, false, true, at(start, 900_000));
        assert!(rule.opening());
        assert_eq!(share(&mut rule, at(start, 900_000)), Some(1.0), "no jump");
        rule.fail();
        rule.close(at(start, 900_100));
        assert!(!rule.has_input() && !rule.failed());
        // Nothing opens, so nothing fails.
        rule.fail();
        assert!(!rule.failed());
    }

    #[test]
    fn without_motion_it_is_there_and_gone_at_once() {
        let start = Instant::now();
        let mut rule = Rule::new();
        rule.still = true;
        rule.poll(true, false, true, start);
        assert_eq!(share(&mut rule, start), Some(1.0));
        rule.ready(at(start, 900));
        assert_eq!(page(&mut rule, at(start, 900)), 1.0);
        rule.close(at(start, 1000));
        assert!(rule.view(at(start, 1000)).is_none());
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
        assert!(!rule.open() && rule.view(start).is_none());
        // The next press asks for it again.
        rule.poll(true, false, true, start);
        assert!(rule.opening());
    }
}

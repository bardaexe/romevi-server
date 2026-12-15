//! A trip, as a state machine that says what to do each frame: the screen fades to black, the
//! player is moved and held still while the floor loads, then let go to drop onto it, and the
//! screen fades back. Whatever ends a trip early lets the player go and takes the black away:
//! the screen is never left black and the player never left frozen.
//!
//! Pure: the times are passed in.

use std::time::{Duration, Instant};

/// The fade to black, before the move.
pub(crate) const FADE_OUT: Duration = Duration::from_millis(400);
/// How long the player is held still after the move, while the floor loads.
pub(crate) const SETTLE: Duration = Duration::from_millis(1000);
/// How long after the move the screen stays black.
pub(crate) const HOLD: Duration = Duration::from_millis(2600);
/// The fade back.
pub(crate) const FADE_IN: Duration = Duration::from_millis(400);
/// A player farther than this from where the trip started (the server moved them meanwhile) is
/// not moved.
pub(crate) const MOVED_AWAY: f32 = 5.0;

/// What to do in the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Do {
    /// The page's black layer on or off.
    Black(bool),
    /// Move the player there, facing `heading` (radians).
    Move { to: [f32; 3], heading: f32 },
    /// Hold the player still, or let them go.
    Freeze(bool),
    /// The camera straight behind the player.
    CameraBehind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Phase {
    FadingOut,
    Settling,
    Holding,
    FadingIn,
    Over,
}

/// A trip under way.
#[derive(Clone, Debug)]
pub(crate) struct Trip {
    from: [f32; 3],
    to: [f32; 3],
    heading: f32,
    phase: Phase,
    /// When the phase's clock began: the start, then the move, then the fade back.
    since: Instant,
    frozen: bool,
    black: bool,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

impl Trip {
    /// A trip from `from` (where the player stands) to `to`, facing `heading`; the screen starts
    /// to go black.
    pub(crate) fn start(now: Instant, from: [f32; 3], to: [f32; 3], heading: f32) -> (Self, Do) {
        let trip = Self {
            from,
            to,
            heading,
            phase: Phase::FadingOut,
            since: now,
            frozen: false,
            black: true,
        };
        (trip, Do::Black(true))
    }

    pub(crate) fn phase(&self) -> Phase {
        self.phase
    }

    pub(crate) fn over(&self) -> bool {
        self.phase == Phase::Over
    }

    /// End now: the player let go and the black taken away, where they are not already.
    pub(crate) fn end(&mut self) -> Vec<Do> {
        let mut out = Vec::new();
        if self.frozen {
            out.push(Do::Freeze(false));
            self.frozen = false;
        }
        if self.black {
            out.push(Do::Black(false));
            self.black = false;
        }
        self.phase = Phase::Over;
        out
    }

    /// One frame: `here` is where the player is (`None`: no ped), `alive` whether they are.
    pub(crate) fn step(&mut self, now: Instant, here: Option<[f32; 3]>, alive: bool) -> Vec<Do> {
        if self.over() {
            return Vec::new();
        }
        let Some(here) = here.filter(|_| alive) else {
            return self.end();
        };
        let elapsed = now.saturating_duration_since(self.since);
        match self.phase {
            Phase::FadingOut if elapsed >= FADE_OUT => {
                if distance(here, self.from) > MOVED_AWAY {
                    return self.end();
                }
                self.phase = Phase::Settling;
                self.since = now;
                self.frozen = true;
                vec![
                    Do::Move {
                        to: self.to,
                        heading: self.heading,
                    },
                    Do::Freeze(true),
                    Do::CameraBehind,
                ]
            }
            Phase::Settling if elapsed >= SETTLE => {
                self.phase = Phase::Holding;
                self.frozen = false;
                vec![Do::Freeze(false), Do::CameraBehind]
            }
            Phase::Holding if elapsed >= HOLD => {
                self.phase = Phase::FadingIn;
                self.since = now;
                self.black = false;
                vec![Do::CameraBehind, Do::Black(false)]
            }
            Phase::FadingIn if elapsed >= FADE_IN => {
                self.phase = Phase::Over;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FROM: [f32; 3] = [-476.02, 1231.23, 8.05];
    const TO: [f32; 3] = [-483.22, 1222.09, 3.83];

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    /// The trip run frame by frame (every 16 ms) until `until` ms, the player standing still
    /// where the trip puts them; what was done, with when.
    fn run(trip: &mut Trip, start: Instant, until: u64) -> Vec<(u64, Do)> {
        let mut done = Vec::new();
        let mut here = FROM;
        for ms in (16..=until).step_by(16) {
            for step in trip.step(at(start, ms), Some(here), true) {
                if let Do::Move { to, .. } = step {
                    here = to;
                }
                done.push((ms, step));
            }
        }
        done
    }

    #[test]
    fn a_trip_fades_moves_settles_holds_and_fades_back() {
        let start = Instant::now();
        let (mut trip, first) = Trip::start(start, FROM, TO, 2.191);
        assert_eq!(first, Do::Black(true));
        let done = run(&mut trip, start, 5000);
        let moved = Do::Move {
            to: TO,
            heading: 2.191,
        };
        // The move at 400 ms (the first frame at or after it), the rest timed from it.
        assert_eq!(
            done,
            [
                (400, moved),
                (400, Do::Freeze(true)),
                (400, Do::CameraBehind),
                (1408, Do::Freeze(false)),
                (1408, Do::CameraBehind),
                (3008, Do::CameraBehind),
                (3008, Do::Black(false)),
            ]
        );
        assert!(trip.over());
        // Over: nothing more, even when ended again.
        assert!(trip.step(at(start, 6000), Some(TO), false).is_empty());
        assert!(trip.end().is_empty());
    }

    #[test]
    fn a_player_moved_away_before_the_move_is_not_moved() {
        let start = Instant::now();
        let (mut trip, _) = Trip::start(start, FROM, TO, 0.0);
        assert!(
            trip.step(
                at(start, 200),
                Some([FROM[0] + 6.0, FROM[1], FROM[2]]),
                true
            )
            .is_empty()
        );
        let done = trip.step(
            at(start, 400),
            Some([FROM[0] + 6.0, FROM[1], FROM[2]]),
            true,
        );
        assert_eq!(done, [Do::Black(false)]);
        assert!(trip.over());
        // A few metres is still the same spot.
        let (mut trip, _) = Trip::start(start, FROM, TO, 0.0);
        let done = trip.step(
            at(start, 400),
            Some([FROM[0] + 4.0, FROM[1], FROM[2]]),
            true,
        );
        assert!(matches!(done[0], Do::Move { .. }));
    }

    #[test]
    fn whatever_ends_a_trip_early_never_leaves_the_screen_black_or_the_player_frozen() {
        let start = Instant::now();
        // End it at every frame of the trip, by death, by losing the ped, or from outside
        // (the world left): what was done adds up to the player free and the screen clear.
        for end_at in (16..=3500).step_by(16) {
            for how in ["dead", "no ped", "outside"] {
                let (mut trip, first) = Trip::start(start, FROM, TO, 1.0);
                let mut done = vec![first];
                done.extend(
                    run(&mut trip, start, end_at - 16)
                        .into_iter()
                        .map(|(_, d)| d),
                );
                let now = at(start, end_at);
                done.extend(match how {
                    "dead" => trip.step(now, Some(TO), false),
                    "no ped" => trip.step(now, None, true),
                    _ => trip.end(),
                });
                assert!(trip.over(), "{how} at {end_at}");
                let black = done.iter().rev().find_map(|d| match d {
                    Do::Black(on) => Some(*on),
                    _ => None,
                });
                let frozen = done.iter().rev().find_map(|d| match d {
                    Do::Freeze(on) => Some(*on),
                    _ => None,
                });
                assert_eq!(black, Some(false), "{how} at {end_at}: {done:?}");
                assert_ne!(frozen, Some(true), "{how} at {end_at}: {done:?}");
            }
        }
    }

    #[test]
    fn the_phases_come_in_order() {
        let start = Instant::now();
        let (mut trip, _) = Trip::start(start, FROM, TO, 1.0);
        let mut seen = vec![trip.phase()];
        let mut here = FROM;
        for ms in (16..=4000).step_by(16) {
            for step in trip.step(at(start, ms), Some(here), true) {
                if let Do::Move { to, .. } = step {
                    here = to;
                }
            }
            if seen.last() != Some(&trip.phase()) {
                seen.push(trip.phase());
            }
        }
        assert_eq!(
            seen,
            [
                Phase::FadingOut,
                Phase::Settling,
                Phase::Holding,
                Phase::FadingIn,
                Phase::Over
            ]
        );
    }
}

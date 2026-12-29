// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which of a game's syncs are answered with a view. A game may sync faster than every
//! [`SPACING`]; each of its syncs is answered while something moves near its player, and as many
//! as at [`SPACING`] otherwise: what is far or stands still is shown as well with half the views.
//! A game that syncs every [`SPACING`] is always answered.
use std::time::Instant;

use romevi_session::datagram::{Pace, SPACING, TAKEN_EARLY};
use romevi_session::{PlayerId, Transform};

use super::Candidate;

/// What moves this near, in metres, is shown at the pace of the syncs...
const NEAR: f32 = 80.0;
/// ...and what is farther by no more than it goes in this many seconds.
const SOON: f32 = 1.0;
/// Slower than this, in metres a second, is standing.
const STILL: f32 = 0.3;
/// A viewer shown more than this many players and entities is in a crowd: twice the views of all
/// of them would cost their line more than each of them gains.
const CROWD: usize = 48;

/// When a viewer's syncs are answered.
#[derive(Clone, Debug, Default)]
pub(crate) struct Answers {
    /// The pace while nothing moves near; none while something does.
    pace: Option<Pace>,
}

impl Answers {
    /// Whether the sync that came at `came` is answered; `brisk`: something moves near.
    pub(crate) fn due(&mut self, brisk: bool, came: Instant) -> bool {
        if brisk {
            self.pace = None;
            return true;
        }
        let pace = self.pace.get_or_insert_with(|| Pace::new(came));
        let due = pace.allows(came, TAKEN_EARLY);
        if due {
            pace.went(came, SPACING);
        }
        due
    }
}

/// Whether something moves near the viewer `at`, of the `others` and the `entities` that may be in
/// the view; `listed`: how many players and entities the last view showed.
pub(crate) fn brisk(
    at: Option<Transform>,
    others: &[(PlayerId, Option<Transform>)],
    entities: &[Candidate],
    listed: usize,
) -> bool {
    let Some(at) = at.map(|pose| pose.position()) else {
        return false;
    };
    if listed > CROWD {
        return false;
    }
    let near = |distance: f32, velocity: [f32; 3]| {
        let speed = length(velocity);
        speed > STILL && distance <= NEAR + speed * SOON
    };
    others.iter().filter_map(|(_, pose)| *pose).any(|pose| {
        let place = pose.position();
        let way = std::array::from_fn(|i| place[i] - at[i]);
        near(length(way), pose.action().velocity)
    }) || entities
        .iter()
        // What the viewer's own game simulates it does not take from the view.
        .any(|entity| !entity.simulating && near(entity.distance, entity.velocity))
}

fn length(v: [f32; 3]) -> f32 {
    v.iter().map(|part| part * part).sum::<f32>().sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Action;
    use std::time::Duration;

    fn moving(x: f32, speed: f32) -> (PlayerId, Option<Transform>) {
        let pose = Transform::new([x, 0.0, 0.0], 0.0).unwrap();
        let action = Action {
            velocity: [speed, 0.0, 0.0],
            ..pose.action()
        };
        (PlayerId::new(2), Some(pose.with_action(action).unwrap()))
    }

    #[test]
    fn a_game_at_the_old_pace_is_always_answered_and_a_faster_one_as_often() {
        let start = Instant::now();
        let answered = |every: u64, brisk: bool| {
            let mut answers = Answers::default();
            (0..200u64)
                .filter(|n| answers.due(brisk, start + Duration::from_millis(n * every)))
                .count()
        };
        assert_eq!(answered(50, false), 200);
        // Five seconds at 40 a second: 20 a second, and the few taken early.
        assert!((100..=104).contains(&answered(25, false)));
        assert_eq!(answered(25, true), 200);
    }

    #[test]
    fn a_calm_moment_after_a_brisk_one_is_answered_at_once() {
        let start = Instant::now();
        let mut answers = Answers::default();
        for n in 0..100u64 {
            assert!(answers.due(true, start + Duration::from_millis(n * 25)));
        }
        assert!(answers.due(false, start + Duration::from_millis(2500)));
    }

    #[test]
    fn what_moves_near_makes_the_views_brisk() {
        let me = Transform::new([0.0; 3], 0.0).unwrap();
        let brisk = |other, listed| brisk(Some(me), &[other], &[], listed);
        assert!(brisk(moving(30.0, 2.0), 1));
        assert!(!brisk(moving(30.0, 0.0), 1), "stands");
        assert!(!brisk(moving(100.0, 2.0), 1), "far");
        assert!(brisk(moving(100.0, 30.0), 1), "far, and soon here");
        assert!(!brisk(moving(30.0, 2.0), CROWD + 1), "a crowd");
    }
}

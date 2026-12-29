// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The default death system (`death_system`, on unless the owner or a resource turns it off for
//! a player): a dead player sees the game's own death screen (the framework's
//! `world/systems/`) and comes back to life by themselves `death_respawn_ms` later.
//!
//! Where: the nearest of the owner's `death_respawn_points`; without any, a place the player
//! walked on foot shortly before, a little away from where they died ([`Trail`]); and the last
//! spawn a resource gave them when there is none. One who dies again within [`SOON`] of coming back
//! did not come back to a good place: they get that last spawn, not a place of their trail.
//!
//! A resource always wins: any spawn it orders for a dead player ends the wait ([`Fallen`]).
//! The rules are `crate::world::rules::respawns`; the spawn itself is a resource's
//! (`Host::spawn`), so everything a spawn does and tells is the same.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use romevi_session::{Transform, action};

use crate::config::{self, Setting, Takes, Value};

/// The game system (`crate::world::features::SYSTEMS`).
pub(crate) const SYSTEM: &str = "death_system";
const AFTER: &str = "death_respawn_ms";
const POINTS: &str = "death_respawn_points";

/// How long a player lies dead before they come back, by default, in milliseconds.
const DEFAULT_AFTER_MS: u64 = 8_000;
/// The longest wait the owner may set: ten minutes.
const MAX_AFTER_MS: u64 = 600_000;
/// The most respawn points read; the rest are left out.
const MAX_POINTS: usize = 256;

pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        AFTER,
        config::place("death", "respawn_ms"),
        Takes::Whole(0, MAX_AFTER_MS, " milliseconds"),
        Value::Whole(DEFAULT_AFTER_MS),
        module_path!(),
    ),
    Setting::live(
        POINTS,
        config::place("death", "respawn_points"),
        Takes::Points { most: MAX_POINTS },
        Value::Unset,
        module_path!(),
    ),
];

/// A place to come back to: where, and which way to face in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub position: [f32; 3],
    pub heading: f32,
}

/// The owner's rule: whether the system is on (a player's or a bucket's own rule counts first),
/// how long the wait is and where players come back.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rule {
    pub on: bool,
    pub after: Duration,
    pub points: Vec<Place>,
}

impl Rule {
    /// From the convars, the system's own switch being `on`.
    pub(crate) fn read(convars: &BTreeMap<String, String>, on: bool) -> Self {
        let after = convars
            .get(AFTER)
            .and_then(|value| value.trim().parse().ok())
            .filter(|after| *after <= MAX_AFTER_MS)
            .unwrap_or(DEFAULT_AFTER_MS);
        Self {
            on,
            after: Duration::from_millis(after),
            points: convars
                .get(POINTS)
                .map_or_else(Vec::new, |text| points(text)),
        }
    }
}

/// The places `text` lists: `x y z` or `x y z heading` (degrees), separated by commas. An entry
/// that is not one is left out.
fn points(text: &str) -> Vec<Place> {
    let place = |entry: &str| {
        let numbers: Vec<f32> = entry
            .split_whitespace()
            .map(|number| {
                number
                    .parse()
                    .ok()
                    .filter(|number: &f32| number.is_finite())
            })
            .collect::<Option<_>>()?;
        let (x, y, z, heading) = match numbers[..] {
            [x, y, z] => (x, y, z, 0.0),
            [x, y, z, heading] => (x, y, z, heading),
            _ => return None,
        };
        Some(Place {
            position: [x, y, z],
            heading: (heading % 360.0).to_radians(),
        })
    };
    text.split(',').filter_map(place).take(MAX_POINTS).collect()
}

/// How far a player moves before another place of theirs is kept, in metres.
const STEP: f32 = 10.0;
/// How many places are kept: the last few hundred metres.
const KEPT: usize = 24;
/// The nearest and the farthest a place on the trail may be from a death to come back to, in
/// metres: not into the same fight, and not across the map.
const AWAY: std::ops::RangeInclusive<f32> = 25.0..=300.0;
/// What a player is not doing while they stand safely.
const UNSAFE: u16 = action::JUMPING
    | action::IN_AIR
    | action::SWIMMING
    | action::RAGDOLL
    | action::DEAD
    | action::IN_VEHICLE
    | action::CLIMBING;
/// What a player is not doing where they may be put back after their connection was lost: a place in
/// the air is none.
const NOT_STANDING: u16 =
    action::JUMPING | action::IN_AIR | action::RAGDOLL | action::DEAD | action::CLIMBING;

/// How far a player walks on from a place, in metres, before it counts as ground: a game does not
/// say that its player falls, or hangs in the air until the ground is loaded.
const WALKED: f32 = 2.0;
/// The steepest that walk may be: metres up or down for each metre on. A fall is steeper.
const STEEPEST: f32 = 1.0;
/// The height a player may gain or lose on the spot, in metres.
const ON_THE_SPOT: f32 = 0.5;

/// A player who dies this soon after they came back by themselves came back to a bad place.
const SOON: Duration = Duration::from_secs(10);

/// Where a player may come back to: where they lately walked on foot, and where they were spawned.
#[derive(Clone, Debug, Default)]
pub(crate) struct Trail {
    /// The oldest first.
    kept: VecDeque<Place>,
    /// Where the player stands now, kept once they walked on from it.
    from: Option<Place>,
    /// The last spawn a resource gave them.
    given: Option<Place>,
    /// Where they last were with something under them: on foot, in the water or in a vehicle.
    stood: Option<Place>,
    /// This system ordered the spawn that is on its way.
    ordered: bool,
    /// When the player came back by this system, unless a resource spawned them since.
    back: Option<Instant>,
}

impl Trail {
    /// The player was put into the world at `place`: by this system when it ordered that, else by
    /// a resource. What they walk on from now counts, nothing across the spawn; and where they walked
    /// before a resource put them elsewhere is no place to come back to any more.
    pub(crate) fn placed(&mut self, place: Place, now: Instant) {
        self.from = None;
        self.stood = Some(place);
        if std::mem::take(&mut self.ordered) {
            self.back = Some(now);
        } else {
            self.given = Some(place);
            self.back = None;
            self.kept.clear();
        }
    }

    /// Where the player last stood, to be put back there after their connection was lost.
    pub(crate) fn stood(&self) -> Option<Place> {
        self.stood
    }

    /// Whether one who died at `when` had only just come back by this system.
    fn died_again(&self, when: Instant) -> bool {
        self.back
            .is_some_and(|back| when.saturating_duration_since(back) < SOON)
    }

    /// The player's accepted `pose`: where they stood safely is kept once they walked on from it,
    /// and moved on by [`STEP`] from the one before.
    pub(crate) fn walked(&mut self, pose: Transform) {
        if !pose.action().has(NOT_STANDING) {
            self.stood = Some(Place {
                position: pose.position(),
                heading: pose.heading(),
            });
        }
        if pose.action().has(UNSAFE) || pose.ride().is_some() {
            self.from = None;
            return;
        }
        let now = Place {
            position: pose.position(),
            heading: pose.heading(),
        };
        let from = *self.from.get_or_insert(now);
        let ([x, y, z], [from_x, from_y, from_z]) = (now.position, from.position);
        let (on, height) = ((x - from_x).hypot(y - from_y), (z - from_z).abs());
        if height > ON_THE_SPOT.max(on * STEEPEST) {
            self.from = Some(now);
        } else if on >= WALKED {
            self.from = Some(now);
            self.keep(from);
        }
    }

    fn keep(&mut self, place: Place) {
        let position = place.position;
        if self
            .kept
            .back()
            .is_some_and(|last| distance(last.position, position) < STEP)
        {
            return;
        }
        if self.kept.len() == KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back(place);
    }

    /// The last place far enough from `died`, and not too far; none when there is none.
    fn away_from(&self, died: [f32; 3]) -> Option<Place> {
        self.kept
            .iter()
            .rev()
            .copied()
            .find(|place| AWAY.contains(&distance(place.position, died)))
    }
}

fn distance(from: [f32; 3], to: [f32; 3]) -> f32 {
    from.iter()
        .zip(to)
        .map(|(from, to)| (from - to).powi(2))
        .sum::<f32>()
        .sqrt()
}

/// Where a player who died at `died`, at the moment `when`, comes back: the nearest of the owner's
/// `points`, else a place they walked, else the last spawn a resource gave them, else where they
/// died. The spawn is on its way from now on.
pub(crate) fn place(points: &[Place], trail: &mut Trail, died: Place, when: Instant) -> Place {
    trail.ordered = true;
    let walked = if trail.died_again(when) {
        // Not the same bad place once more.
        trail.kept.clear();
        None
    } else {
        trail.away_from(died.position)
    };
    points
        .iter()
        .min_by(|one, other| {
            distance(one.position, died.position)
                .total_cmp(&distance(other.position, died.position))
        })
        .copied()
        .or(walked)
        .or(trail.given)
        .unwrap_or(died)
}

/// A seat's wait for the default respawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Fallen {
    /// Alive, or not seen dead yet.
    #[default]
    Up,
    /// Dead; the wait counts from here.
    Since(Instant),
    /// Dead, and a spawn was ordered: by a resource, or by this system.
    Handled,
}

impl Fallen {
    /// When the player was first seen dead; `now` for one whose wait has not begun.
    pub(crate) fn since(&self, now: Instant) -> Instant {
        match self {
            Self::Since(since) => *since,
            Self::Up | Self::Handled => now,
        }
    }

    /// A spawn was ordered, or the player was taken out of the world: a dead player's wait ends.
    pub(crate) fn handled(&mut self) {
        if matches!(self, Self::Since(_)) {
            *self = Self::Handled;
        }
    }

    /// The seat at `now`: `dead` or alive, the system `on` for the player. Whether their wait of
    /// `after` is over, once. While the system is off the wait does not run.
    pub(crate) fn due(&mut self, (dead, on): (bool, bool), after: Duration, now: Instant) -> bool {
        if !dead {
            *self = Self::Up;
            return false;
        }
        match *self {
            Self::Handled => false,
            Self::Since(since) if on => {
                let over = now.saturating_duration_since(since) >= after;
                if over {
                    *self = Self::Handled;
                }
                over
            }
            Self::Up | Self::Since(_) => {
                let over = on && after.is_zero();
                *self = if over {
                    Self::Handled
                } else {
                    Self::Since(now)
                };
                over
            }
        }
    }

    /// The same wait on a new connection: a spawn ordered on the old one is void, so the wait
    /// starts again.
    pub(crate) fn reconnected(self) -> Self {
        match self {
            Self::Since(_) => self,
            Self::Up | Self::Handled => Self::Up,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Action;

    fn at(x: f32) -> Place {
        Place {
            position: [x, 0.0, 10.0],
            heading: 0.0,
        }
    }

    fn pose(x: f32, flags: u16) -> Transform {
        Transform::new([x, 0.0, 10.0], 0.0)
            .unwrap()
            .with_action(Action {
                flags,
                ..Action::default()
            })
            .unwrap()
    }

    #[test]
    fn the_rule_is_the_owner_s() {
        let convars = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        let default = Rule::read(&convars(&[]), true);
        assert_eq!(default.after, Duration::from_secs(8));
        assert!(default.on && default.points.is_empty());
        let set = Rule::read(
            &convars(&[
                (AFTER, "2500"),
                (POINTS, "1 2 3 180, nonsense, 4 5, 7 8 9,"),
            ]),
            false,
        );
        assert!(!set.on);
        assert_eq!(set.after, Duration::from_millis(2_500));
        assert_eq!(set.points.len(), 2, "what is not a place is left out");
        assert_eq!(set.points[0].position, [1.0, 2.0, 3.0]);
        assert!((set.points[0].heading - std::f32::consts::PI).abs() < 1e-5);
        assert_eq!(set.points[1].heading, 0.0);
    }

    #[test]
    fn a_player_comes_back_at_the_nearest_point_else_where_they_stood() {
        let now = Instant::now();
        let mut trail = Trail::default();
        for x in [0.0, 4.0, 40.0, 60.0, 90.0] {
            trail.walked(pose(x, 0));
        }
        trail.walked(pose(200.0, action::SWIMMING));
        trail.walked(pose(210.0, action::IN_VEHICLE));
        assert_eq!(
            trail.kept.len(),
            3,
            "4 m on is the same place; the last one, water and a car are none"
        );
        assert_eq!(
            place(&[], &mut trail, at(100.0), now),
            at(60.0),
            "the last one 25 m away"
        );
        assert_eq!(
            place(&[], &mut trail, at(5_000.0), now),
            at(5_000.0),
            "none is near"
        );
        assert_eq!(
            place(&[at(900.0), at(-50.0)], &mut trail, at(100.0), now),
            at(-50.0)
        );
    }

    #[test]
    fn who_lost_the_connection_in_the_air_comes_back_where_they_last_stood() {
        let mut trail = Trail::default();
        assert_eq!(trail.stood(), None);
        trail.placed(at(5.0), Instant::now());
        assert_eq!(trail.stood(), Some(at(5.0)));
        trail.walked(pose(40.0, action::IN_VEHICLE));
        assert_eq!(trail.stood(), Some(at(40.0)));
        for in_the_air in [action::IN_AIR, action::JUMPING, action::RAGDOLL] {
            trail.walked(pose(60.0, in_the_air));
            assert_eq!(trail.stood(), Some(at(40.0)));
        }
        trail.walked(pose(80.0, action::SWIMMING));
        assert_eq!(trail.stood(), Some(at(80.0)));
    }

    #[test]
    fn the_trail_forgets_its_oldest() {
        let mut trail = Trail::default();
        for step in 0..KEPT + 5 {
            trail.walked(pose(step as f32 * STEP, 0));
        }
        assert_eq!(trail.kept.len(), KEPT);
        assert_eq!(trail.kept[0], at(4.0 * STEP));
    }

    #[test]
    fn a_fall_the_game_does_not_tell_of_is_no_place_to_come_back_to() {
        let high = |x: f32, height: f32| Transform::new([x, 0.0, height], 0.0).unwrap();
        let mut trail = Trail::default();
        // Moved into the air, held there, then down 60 m, drifting a little.
        for _ in 0..40 {
            trail.walked(high(0.0, 63.0));
        }
        for step in 0..60 {
            let step = step as f32;
            trail.walked(high(step * 0.1, 63.0 - step));
        }
        assert!(trail.kept.is_empty(), "{trail:?}");
        let died = Place {
            position: [6.0, 0.0, 3.0],
            heading: 0.0,
        };
        assert_eq!(place(&[], &mut trail, died, Instant::now()), died);
        // Up a stair is ground.
        for step in 0..60 {
            let step = step as f32 * 0.25;
            trail.walked(high(step, 3.0 + step * 0.6));
        }
        assert!(!trail.kept.is_empty());
    }

    #[test]
    fn without_a_place_they_walked_it_is_the_spawn_they_were_given() {
        let start = Instant::now();
        let spawn = at(1_000.0);
        let mut trail = Trail::default();
        trail.placed(spawn, start);
        // Right after joining, in a car, in water: nowhere they walked.
        trail.walked(pose(1_000.0, 0));
        trail.walked(pose(1_200.0, action::IN_VEHICLE));
        trail.walked(pose(1_250.0, action::SWIMMING));
        assert_eq!(place(&[], &mut trail, at(1_250.0), start), spawn);
    }

    #[test]
    fn nobody_comes_back_to_where_they_walked_before_a_resource_moved_them() {
        let start = Instant::now();
        let mut trail = Trail::default();
        for x in [0.0, 20.0, 40.0] {
            trail.walked(pose(x, 0));
        }
        // A script puts them 200 m on; they die a few steps from there.
        let given = at(240.0);
        trail.placed(given, start);
        trail.walked(pose(240.0, 0));
        trail.walked(pose(244.0, 0));
        assert_eq!(place(&[], &mut trail, at(244.0), start), given);
    }

    #[test]
    fn one_who_dies_again_at_once_gets_the_spawn_they_were_given() {
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let mut trail = Trail::default();
        trail.placed(at(1_000.0), start);
        for x in [0.0, 20.0, 40.0] {
            trail.walked(pose(x, 0));
        }
        let back = place(&[], &mut trail, at(60.0), later(60));
        assert_eq!(back, at(20.0), "where they walked");
        trail.placed(back, later(68));
        // Dead again two seconds on.
        let again = place(&[], &mut trail, at(20.0), later(70));
        assert_eq!(again, at(1_000.0));
        trail.placed(again, later(78));
        // Much later it is where they walked once more, and the given spawn is still known.
        for x in [1_000.0, 1_020.0, 1_040.0] {
            trail.walked(pose(x, 0));
        }
        assert_eq!(place(&[], &mut trail, at(1_060.0), later(300)), at(1_020.0));
        assert_eq!(trail.given, Some(at(1_000.0)));
    }

    #[test]
    fn a_wait_ends_once_and_a_resource_ends_it_first() {
        let start = Instant::now();
        let later = |seconds| start + Duration::from_secs(seconds);
        let after = Duration::from_secs(8);
        let mut fallen = Fallen::default();
        assert!(!fallen.due((false, true), after, start));
        assert!(!fallen.due((true, true), after, start));
        assert!(!fallen.due((true, true), after, later(7)));
        assert!(fallen.due((true, true), after, later(8)));
        assert!(!fallen.due((true, true), after, later(60)), "once");
        assert!(!fallen.due((false, true), after, later(61)));
        assert_eq!(fallen, Fallen::Up);
        // A resource spawned them first.
        assert!(!fallen.due((true, true), after, later(70)));
        fallen.handled();
        assert!(!fallen.due((true, true), after, later(90)));
        // Off: the wait runs only from when it is on.
        let mut fallen = Fallen::default();
        assert!(!fallen.due((true, false), after, start));
        assert!(!fallen.due((true, false), after, later(20)));
        assert!(!fallen.due((true, true), after, later(27)));
        assert!(fallen.due((true, true), after, later(28)));
    }

    #[test]
    fn a_reconnect_keeps_a_wait_and_voids_a_spawn() {
        let now = Instant::now();
        assert_eq!(Fallen::Since(now).reconnected(), Fallen::Since(now));
        assert_eq!(Fallen::Handled.reconnected(), Fallen::Up);
    }
}

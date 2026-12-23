// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The default death system (`death_system`, on unless the owner or a resource turns it off for
//! a player): a dead player sees the game's own death screen (the framework's
//! `world/systems/`) and comes back to life by themselves `death_respawn_ms` later.
//!
//! Where: the nearest of the owner's `death_respawn_points`; without any, a place the player
//! stood safely on foot shortly before, a little away from where they died ([`Trail`]); and
//! where they died when there is none.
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

/// Where a player lately stood safely on foot, the oldest first.
#[derive(Clone, Debug, Default)]
pub(crate) struct Trail(VecDeque<Place>);

impl Trail {
    /// The player's accepted `pose`: kept when they stand safely and moved on by [`STEP`].
    pub(crate) fn walked(&mut self, pose: Transform) {
        if pose.action().has(UNSAFE) || pose.ride().is_some() {
            return;
        }
        let position = pose.position();
        if self
            .0
            .back()
            .is_some_and(|last| distance(last.position, position) < STEP)
        {
            return;
        }
        if self.0.len() == KEPT {
            self.0.pop_front();
        }
        self.0.push_back(Place {
            position,
            heading: pose.heading(),
        });
    }

    /// The last place far enough from `died`, and not too far; none when there is none.
    fn away_from(&self, died: [f32; 3]) -> Option<Place> {
        self.0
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

/// Where a player who died at `died` comes back: the nearest of the owner's `points`, else a
/// safe place on their `trail`, else where they died.
pub(crate) fn place(points: &[Place], trail: &Trail, died: Place) -> Place {
    points
        .iter()
        .min_by(|one, other| {
            distance(one.position, died.position)
                .total_cmp(&distance(other.position, died.position))
        })
        .copied()
        .or_else(|| trail.away_from(died.position))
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
        let mut trail = Trail::default();
        for x in [0.0, 4.0, 40.0, 60.0, 90.0] {
            trail.walked(pose(x, 0));
        }
        trail.walked(pose(200.0, action::SWIMMING));
        trail.walked(pose(210.0, action::IN_VEHICLE));
        assert_eq!(
            trail.0.len(),
            4,
            "4 m on is the same place; water and a car are none"
        );
        assert_eq!(
            place(&[], &trail, at(100.0)),
            at(60.0),
            "the last one 25 m away"
        );
        assert_eq!(place(&[], &trail, at(5_000.0)), at(5_000.0), "none is near");
        assert_eq!(place(&[at(900.0), at(-50.0)], &trail, at(100.0)), at(-50.0));
    }

    #[test]
    fn the_trail_forgets_its_oldest() {
        let mut trail = Trail::default();
        for step in 0..KEPT + 5 {
            trail.walked(pose(step as f32 * STEP, 0));
        }
        assert_eq!(trail.0.len(), KEPT);
        assert_eq!(trail.0[0], at(5.0 * STEP));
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

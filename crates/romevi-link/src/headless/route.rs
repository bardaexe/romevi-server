// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where a headless player is at a moment: a [`Place`], a loop around a point ([`Circle`]), and
//! a move toward a place no faster than the server believes ([`toward`]).

use romevi_session::{Action, Combat, Gait, Transform, action};
use std::f32::consts::{PI, TAU};
use std::time::Duration;

/// How often a headless player syncs: as often as the game does.
pub const TICK: Duration = Duration::from_millis(50);

/// The radius of the loop a walking headless player goes round, in metres.
pub const WALK_RADIUS: f32 = 10.0;
/// How fast a walking headless player goes round its loop, in metres a second: a walk.
pub const WALK_SPEED: f32 = 1.5;
/// The fastest a headless player moves to reach a place it is not at (a path's start, a
/// vehicle), in metres a second: well below the most the server believes a player moves (150).
pub const TRAVEL_SPEED: f32 = 60.0;

/// A headless player's place: where it is (metres, the game's world), which way it faces (the
/// game's heading in radians, within ±π: 0 faces north, a quarter turn faces west), and how it
/// moves (metres a second).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub position: [f32; 3],
    pub heading: f32,
    pub velocity: [f32; 3],
    pub doing: Doing,
}

/// What a headless player does besides moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doing {
    /// Bits of [`action`].
    pub flags: u16,
    /// The weapon in its hand (the game's hash; 0 none): aimed straight ahead while it aims or shoots.
    pub weapon: u32,
}

/// How far ahead of it a headless player aims, in metres.
const AIMS_AHEAD: f32 = 20.0;
/// How far over its place its aim is, in metres.
const AIMS_OVER: f32 = 0.5;
/// The health a headless player with a weapon says it has: a game's usual one.
const HEALTH: u16 = 200;

impl Place {
    /// Standing at `position`, facing `heading` (radians).
    pub fn standing(position: [f32; 3], heading: f32) -> Self {
        Self {
            position,
            heading: wrap(heading),
            velocity: [0.0; 3],
            doing: Doing::default(),
        }
    }

    /// The pose a game would send for this place, on foot, with the gait its speed gives;
    /// none for numbers the motion format refuses.
    pub fn transform(&self) -> Option<Transform> {
        Transform::new(self.position, wrap(self.heading))
            .ok()?
            .with_action(Action {
                velocity: self.velocity,
                gait: Gait::of_velocity(self.velocity),
                flags: self.doing.flags,
            })
            .ok()?
            .with_combat(self.combat())
            .ok()
    }

    /// What it says of its weapon; none without one.
    fn combat(&self) -> Option<Combat> {
        let aims = self.doing.flags & (action::AIMING | action::SHOOTING) != 0;
        let [x, y, z] = self.position;
        let (sine, cosine) = self.heading.sin_cos();
        (self.doing.weapon != 0).then_some(Combat {
            weapon: self.doing.weapon,
            health: HEALTH,
            max_health: HEALTH,
            aim: aims.then_some([
                x - sine * AIMS_AHEAD,
                y + cosine * AIMS_AHEAD,
                z + AIMS_OVER,
            ]),
        })
    }
}

/// An angle in radians brought within ±π.
pub fn wrap(angle: f32) -> f32 {
    if !angle.is_finite() {
        return 0.0;
    }
    let turned = angle.rem_euclid(TAU);
    if turned > PI { turned - TAU } else { turned }
}

/// The game's heading (radians) of a move along `delta`: 0 for north (+y), a quarter turn for
/// west (−x). None for no move over the ground.
pub fn heading_of(delta: [f32; 3]) -> Option<f32> {
    let ground = (delta[0].powi(2) + delta[1].powi(2)).sqrt();
    (ground > f32::EPSILON).then(|| (-delta[0]).atan2(delta[1]))
}

/// The distance between two places, in metres.
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// A loop at walking pace that starts and ends at `start`: its centre is [`WALK_RADIUS`] east
/// of it, and it goes round anticlockwise seen from above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub centre: [f32; 3],
    pub radius: f32,
    pub speed: f32,
}

impl Circle {
    /// The walking loop through `start`.
    pub fn through(start: [f32; 3]) -> Self {
        Self {
            centre: [start[0] + WALK_RADIUS, start[1], start[2]],
            radius: WALK_RADIUS,
            speed: WALK_SPEED,
        }
    }

    /// Where on the loop it is `elapsed` after it set out from its start.
    pub fn at(&self, elapsed: Duration) -> Place {
        // From the centre, the start lies west (half a turn).
        let angle = PI + self.speed / self.radius * elapsed.as_secs_f32();
        let (sin, cos) = angle.sin_cos();
        let position = [
            self.centre[0] + self.radius * cos,
            self.centre[1] + self.radius * sin,
            self.centre[2],
        ];
        // Anticlockwise: along the tangent (−sin, cos).
        let velocity = [-self.speed * sin, self.speed * cos, 0.0];
        Place {
            position,
            heading: heading_of(velocity).unwrap_or(0.0),
            velocity,
            doing: Doing::default(),
        }
    }
}

/// From `from`, toward `target` over `step`: at the target when it is within reach of
/// [`TRAVEL_SPEED`], otherwise that far along the line to it, facing it, with that speed.
pub fn toward(from: [f32; 3], target: &Place, step: Duration) -> Place {
    let reach = TRAVEL_SPEED * step.as_secs_f32();
    let gap = distance(from, target.position);
    if gap <= reach {
        return *target;
    }
    let delta = [
        target.position[0] - from[0],
        target.position[1] - from[1],
        target.position[2] - from[2],
    ];
    let share = reach / gap;
    let seconds = step.as_secs_f32().max(f32::EPSILON);
    Place {
        position: [
            from[0] + delta[0] * share,
            from[1] + delta[1] * share,
            from[2] + delta[2] * share,
        ],
        heading: heading_of(delta).unwrap_or(target.heading),
        velocity: [
            delta[0] * share / seconds,
            delta[1] * share / seconds,
            delta[2] * share / seconds,
        ],
        doing: Doing::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        distance(a, b) < 1e-3
    }

    #[test]
    fn the_walking_loop_starts_at_its_start_and_comes_back_to_it() {
        let circle = Circle::through([100.0, 200.0, 30.0]);
        let first = circle.at(Duration::ZERO);
        assert!(near(first.position, [100.0, 200.0, 30.0]), "{first:?}");
        // Setting out from the west of the centre anticlockwise: south first.
        assert!(near(first.velocity, [0.0, -WALK_SPEED, 0.0]), "{first:?}");
        assert!((first.heading.abs() - PI).abs() < 1e-3, "faces south");
        let round = TAU * WALK_RADIUS / WALK_SPEED;
        let back = circle.at(Duration::from_secs_f32(round));
        assert!(distance(back.position, first.position) < 0.01, "{back:?}");
        // Always on the loop, at walking speed.
        for second in 0..60 {
            let place = circle.at(Duration::from_secs(second));
            assert!((distance(place.position, circle.centre) - WALK_RADIUS).abs() < 1e-3);
            assert_eq!(
                place.transform().unwrap().action().gait,
                romevi_session::Gait::Walk
            );
        }
    }

    #[test]
    fn headings_follow_the_game() {
        assert_eq!(heading_of([0.0, 1.0, 0.0]), Some(0.0));
        assert!((heading_of([-1.0, 0.0, 0.0]).unwrap() - PI / 2.0).abs() < 1e-6);
        assert!((heading_of([1.0, 0.0, 0.0]).unwrap() + PI / 2.0).abs() < 1e-6);
        assert_eq!(
            heading_of([0.0, 0.0, 5.0]),
            None,
            "straight up is no heading"
        );
        assert!((wrap(3.0 * PI) - PI).abs() < 1e-5);
        assert!((wrap(-PI / 2.0 - TAU) + PI / 2.0).abs() < 1e-5);
        assert_eq!(wrap(f32::NAN), 0.0);
    }

    #[test]
    fn a_far_place_is_reached_at_travel_speed() {
        let target = Place::standing([1000.0, 0.0, 0.0], 0.0);
        let moved = toward([0.0; 3], &target, TICK);
        let reach = TRAVEL_SPEED * TICK.as_secs_f32();
        assert!(near(moved.position, [reach, 0.0, 0.0]), "{moved:?}");
        assert!(near(moved.velocity, [TRAVEL_SPEED, 0.0, 0.0]), "{moved:?}");
        // Within reach: there at once, as the target is.
        let close = toward([999.0, 0.0, 0.0], &target, TICK);
        assert_eq!(close, target);
    }
}

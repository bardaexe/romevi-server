// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commits dc54648c and 7f158665:
// `mods/sixm/src/roll.rs` (`pace`, `heading_of`, `toward`, `choose`, `pushed_back`, `rise`,
// `lines`, `onward`, `Owed` and their constants). Changed by the ROME VI contributors, 2026: the
// way is chosen from the body's motion or facing (no stick or camera); the clock is passed in;
// named constants.

//! How a roll carries the body: its speed over the roll, its way, the lines looked along for
//! walls, the ground it may go on, and a Jump kept for a roll that is then refused.

use std::time::{Duration, Instant};

use super::keys::{SECONDS, curve};

/// The fastest a roll carries the body (metres a second).
pub const FASTEST: f32 = 6.5;
/// The speed at the roll's peak, at least (metres a second).
const PEAK: f32 = 5.2;
/// The speed the roll leaves the body with: at least, at most (metres a second).
const LEAVE_SLOWEST: f32 = 0.8;
const LEAVE_FASTEST: f32 = 3.5;
/// A body moving this fast (metres a second) rolls the way it moves, else the way it faces.
const MOVING: f32 = 0.7;
/// A drop this deep (metres) ends a roll...
pub const LEDGE: f32 = 0.7;
/// ...and so does a step this high.
pub const CLIMB: f32 = 0.45;
/// The most the body rises and sinks in one step of a roll (metres): stairs a little at a time.
const MOST_RISE: f32 = 0.15;
const MOST_SINK: f32 = 0.12;
/// How far past the step the lines look for walls (metres)...
const REACH: f32 = 0.35;
/// ...from each side of the body's middle...
const SIDE: f32 = 0.25;
/// ...at these heights from its place (metres): the knees, the waist, the chest.
const HEIGHTS: [f32; 3] = [-0.5, -0.1, 0.3];
/// The body's place is this high over the ground under it (metres): else it is not standing on
/// it.
const FEET: std::ops::Range<f32> = 0.4..1.6;
/// How much farther than the step the ground is looked at beyond it (metres).
pub const BEYOND: f32 = 0.3;
/// A step shorter than this is no step: being pushed back is not measured on it.
const LEAST_STEP: f32 = 0.005;
/// A body pushed back more than this share of its step met something.
const PUSHED: f32 = 0.5;
/// How long a Jump kept for a queued roll may still be given back.
pub const OWED: Duration = Duration::from_millis(400);

/// How fast the roll carries a body that entered it at `entered` metres a second, `t` seconds
/// in: never slowing a runner at once, carrying one standing.
pub fn pace(entered: f32, t: f32) -> f32 {
    let entered = entered.clamp(0.0, FASTEST);
    let peak = entered.max(PEAK);
    let leave = entered.clamp(LEAVE_SLOWEST, LEAVE_FASTEST);
    #[rustfmt::skip]
    let keys = [
        (0.00, [entered]),
        (0.16, [peak * 0.92]),
        (0.45, [peak]),
        (0.72, [(peak * 0.6).max(leave)]),
        (0.90, [leave]),
        (1.00, [leave * 0.8]),
    ];
    curve(&keys, t / SECONDS)[0]
}

/// The heading (radians, 0 north, the game's way round) of a direction on the ground.
pub fn heading_of(x: f32, y: f32) -> f32 {
    (-x).atan2(y)
}

/// The direction on the ground of a heading (radians).
pub fn toward(way: f32) -> [f32; 2] {
    let (sin, cos) = way.sin_cos();
    [-sin, cos]
}

/// The roll's way: the way the body moves, else the way it faces (radians).
pub fn choose(moving: [f32; 2], facing: f32) -> f32 {
    if moving[0].hypot(moving[1]) > MOVING {
        return heading_of(moving[0], moving[1]);
    }
    facing
}

/// Whether the body, put at `put` with a step `step` long along `way` and found at `here`, was
/// pushed back by something it met.
pub fn pushed_back(put: [f32; 3], here: [f32; 3], way: f32, step: f32) -> bool {
    let [x, y] = toward(way);
    step > LEAST_STEP && (here[0] - put[0]) * x + (here[1] - put[1]) * y < -PUSHED * step
}

/// How much the body rises on its step, from its place's height `z` and the ground under it,
/// at the step's end and beyond: why not, where it may not go on.
pub fn rise(
    z: f32,
    below: Option<f32>,
    next: Option<f32>,
    beyond: Option<f32>,
) -> Result<f32, &'static str> {
    let (Some(below), Some(next), Some(beyond)) = (below, next, beyond) else {
        return Err("no ground found");
    };
    if !FEET.contains(&(z - below)) {
        return Err("no ground underfoot");
    }
    if below - next.min(beyond) >= LEDGE {
        return Err("a drop");
    }
    if next.max(beyond) - below >= CLIMB {
        return Err("a high step");
    }
    Ok((next - below).clamp(-MOST_SINK, MOST_RISE))
}

/// The lines looked along for a wall from `here` on a step `step` long along `way`: straight
/// ahead from each side and the middle at three heights, and two across the body at the waist.
pub fn lines(
    here: [f32; 3],
    way: [f32; 2],
    step: f32,
) -> impl Iterator<Item = ([f32; 3], [f32; 3])> {
    let [x, y] = way;
    let at = move |side: f32, far: f32, up: f32| {
        [
            here[0] + y * side + x * far,
            here[1] - x * side + y * far,
            here[2] + up,
        ]
    };
    let straight = HEIGHTS
        .into_iter()
        .flat_map(|up| [-SIDE, 0.0, SIDE].map(|side| (side, side, up)));
    let across = [(-SIDE, SIDE, HEIGHTS[1]), (SIDE, -SIDE, HEIGHTS[1])];
    straight
        .chain(across)
        .map(move |(from, to, up)| (at(from, 0.0, up), at(to, step + REACH, up)))
}

/// How far to go on from `here`: the step, and what the last put fell short of along the way
/// (a shove to the side is not taken back).
pub fn onward(here: [f32; 3], put: Option<[f32; 3]>, way: [f32; 2], step: f32) -> f32 {
    let gained = put.map_or(0.0, |put| {
        (put[0] - here[0]) * way[0] + (put[1] - here[1]) * way[1]
    });
    (gained + step).max(0.0)
}

/// A Jump press kept from the game for a roll that starts later (one pressed during the roll
/// before). If that roll is refused, the jump is given back.
#[derive(Debug, Default)]
pub struct Owed(Option<Instant>);

impl Owed {
    /// A press kept at `now` (the first one counts).
    pub fn took(&mut self, now: Instant) {
        self.0.get_or_insert(now);
    }

    /// Whether the jump must be given back, once the roll it was kept for started (`true`) or
    /// was refused.
    pub fn settle(&mut self, started: bool, now: Instant) -> bool {
        self.0
            .take()
            .is_some_and(|at| !started && now.saturating_duration_since(at) < OWED)
    }
}

#[cfg(test)]
mod tests {
    use super::super::keys::wrap;
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        wrap(a - b).abs() < 0.001
    }

    #[test]
    fn it_carries_a_standing_player_and_never_slows_a_runner_at_once() {
        let steps = 400;
        let moment = |i: usize| SECONDS * i as f32 / steps as f32;
        let travel = |entered| {
            (0..steps)
                .map(|i| pace(entered, moment(i)) * SECONDS / steps as f32)
                .sum::<f32>()
        };
        assert!((2.8..4.2).contains(&travel(0.0)), "{}", travel(0.0));
        assert!(travel(6.0) > travel(0.0));
        assert!((0..steps / 2).all(|i| pace(6.0, moment(i)) >= 5.4));
        assert!((0..=steps).all(|i| pace(40.0, moment(i)) <= FASTEST + 0.001));
    }

    #[test]
    fn it_goes_the_way_the_body_moves_or_faces() {
        let quarter = std::f32::consts::FRAC_PI_2;
        assert!(near(choose([0.0, 0.0], 0.4), 0.4));
        assert!(near(choose([0.3, 0.3], 0.4), 0.4), "too slow to count");
        assert!(near(choose([-2.0, 0.0], 0.4), quarter), "west");
        assert!(near(choose([0.0, 3.0], 0.4), 0.0), "north");
        let [x, y] = toward(quarter);
        assert!((x + 1.0).abs() < 0.001 && y.abs() < 0.001);
        assert!(near(heading_of(x, y), quarter));
    }

    #[test]
    fn it_stops_where_the_ground_is_unknown_too_low_or_too_high() {
        let on = |next, beyond| rise(10.9, Some(10.0), Some(next), Some(beyond));
        assert_eq!(on(10.05, 10.1).map(|r| (r * 100.0).round()), Ok(5.0));
        assert_eq!(
            on(10.3, 10.34),
            Ok(MOST_RISE),
            "stairs are climbed a little at a time"
        );
        assert_eq!(on(9.5, 9.4), Ok(-MOST_SINK));
        assert_eq!(on(10.0, 10.0 - LEDGE - 0.1), Err("a drop"));
        assert_eq!(on(10.0, 10.0 + CLIMB + 0.1), Err("a high step"));
        for (below, next, beyond) in [
            (None, Some(1.0), Some(1.0)),
            (Some(1.0), None, Some(1.0)),
            (Some(1.0), Some(1.0), None),
        ] {
            assert_eq!(rise(1.9, below, next, beyond), Err("no ground found"));
        }
        let flat = |z, ground| rise(z, Some(ground), Some(ground), Some(ground));
        assert_eq!(flat(0.9, 0.0), Ok(0.0), "the ground can be at sea level");
        assert_eq!(
            flat(3.8, 0.0),
            Err("no ground underfoot"),
            "0 is also what the game says with nothing loaded"
        );
        assert_eq!(
            flat(12.4, 10.0),
            Err("no ground underfoot"),
            "the road below a truck bed"
        );
    }

    #[test]
    fn the_whole_body_is_looked_for_in_the_way() {
        let here = [5.0, -3.0, 20.0];
        for way in [0f32, 1.1, -2.6] {
            let [x, y] = toward(way);
            let along = |p: [f32; 3]| (p[0] - here[0]) * x + (p[1] - here[1]) * y;
            let across = |p: [f32; 3]| (p[0] - here[0]) * y - (p[1] - here[1]) * x;
            let hits = |wall: f32, half: f32, side: f32, (low, high): (f32, f32)| {
                lines(here, [x, y], 0.1).any(|(a, b)| {
                    let k = (wall - along(a)) / (along(b) - along(a));
                    let off = across(a) + (across(b) - across(a)) * k;
                    (0.0..=1.0).contains(&k)
                        && (off - side).abs() <= half
                        && (low..=high).contains(&(a[2] - here[2]))
                })
            };
            assert!(hits(0.44, 5.0, 0.0, (-0.9, 1.5)), "a wall");
            assert!(
                !hits(0.47, 5.0, 0.0, (-0.9, 1.5)),
                "one further off than the step and the body"
            );
            assert!(hits(0.44, 5.0, 0.0, (-0.9, -0.45)), "a low one");
            assert!(hits(0.44, 5.0, 0.0, (-0.15, -0.05)), "a table top");
            assert!(!hits(0.44, 5.0, 0.0, (-0.9, -0.6)), "a kerb");
            for side in [-0.2f32, -0.12, 0.0, 0.08, 0.2] {
                let near = (0..45).any(|i| hits(0.45 - 0.01 * i as f32, 0.05, side, (-0.9, 1.5)));
                assert!(near, "a post {side} m beside the middle");
            }
        }
    }

    #[test]
    fn a_shove_to_the_side_is_not_taken_back() {
        let way = toward(0.0);
        let here = [1.0, 2.0, 3.0];
        assert!((onward(here, None, way, 0.1) - 0.1).abs() < 0.0001);
        assert!((onward(here, Some([1.8, 2.02, 3.0]), way, 0.1) - 0.12).abs() < 0.0001);
        assert_eq!(onward(here, Some([1.0, 1.5, 3.0]), way, 0.1), 0.0);
    }

    #[test]
    fn a_wall_is_noticed_at_any_frame_rate() {
        for rate in [30.0, 60.0, 144.0] {
            let step = 4.5 / rate;
            let put = [10.0, 10.0, 1.0];
            assert!(
                pushed_back(put, [10.0, 10.0 - step, 1.0], 0.0, step),
                "{rate}"
            );
            assert!(!pushed_back(put, [10.0, 10.02, 1.0], 0.0, step));
            assert!(!pushed_back(put, [10.0 - step, 10.0, 1.0], 0.0, step));
        }
        assert!(!pushed_back([1.0, 1.0, 1.0], [1.0, 0.999, 1.0], 0.0, 0.001));
    }

    #[test]
    fn a_jump_kept_for_a_refused_roll_is_given_back() {
        let at = Instant::now();
        let later = |ms: u64| at + Duration::from_millis(ms);
        let mut owed = Owed::default();
        assert!(!owed.settle(false, at), "nothing was kept");
        owed.took(at);
        assert!(!owed.settle(true, later(100)), "the roll started");
        owed.took(at);
        owed.took(later(200));
        assert!(
            owed.settle(false, later(300)),
            "refused: given back, timed from the first press"
        );
        assert!(!owed.settle(false, later(310)), "only once");
        owed.took(at);
        assert!(!owed.settle(false, later(500)), "too late to jump now");
    }
}

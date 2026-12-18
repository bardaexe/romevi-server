// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How a copy of a vehicle another game drives follows it on the ground: pushed by velocity, the
//! driver's own plus what closes the gap to where the views have it, and otherwise left to its own
//! wheels, weight and suspension. Only far off (farther the faster it goes) or fallen through the
//! road is it put in place. Pure: what the copy is told comes from what it is and what is wanted.

use romevi_session::entity::Body;

/// Farther than this from where it should be, in metres, a copy is put there...
pub(super) const SNAP_BASE: f32 = 12.0;
/// ...plus this many metres for each metre a second it goes: a fast car's played-back place is
/// farther from its copy with nothing wrong.
pub(super) const SNAP_PER_SPEED: f32 = 0.25;

/// What share of the gap across the push closes each second: about half a second to close it.
pub(super) const CLOSE_RATE: f32 = 2.0;
/// The most the push adds to the driver's velocity, in metres a second, at rest...
const CORRECTION_BASE: f32 = 2.5;
/// ...plus this for each metre a second it goes...
const CORRECTION_PER_SPEED: f32 = 0.2;
/// ...and never more than this.
const CORRECTION_MOST: f32 = 7.0;

/// Within this many metres of the wanted height, and climbing no faster than its climb allows, a
/// copy's height is its own wheels' and weight's: forced, a car floats.
const GROUNDED_HEIGHT: f32 = 2.0;
/// How fast a car on its wheels may climb or fall, in metres a second, at rest...
const CLIMB_BASE: f32 = 2.5;
/// ...plus this share of its speed across (a fast car on a hill climbs several metres a second).
const CLIMB_PER_SPEED: f32 = 0.2;
/// How far its own vertical speed may stray from the driver's while its wheels carry it.
const OWN_VERTICAL_SPREAD: f32 = 2.0;
/// The most the push adds upward or downward to close the height, in metres a second.
const HEIGHT_CORRECTION_MOST: f32 = 3.0;

/// A copy this many metres below where it should be...
const UNDER_DEPTH: f32 = 4.0;
/// ...within this many metres across...
const UNDER_ACROSS: f32 = 15.0;
/// ...and still falling faster than this (metres a second, downward) went through the road:
/// nothing physical brings it back up.
const UNDER_FALLING: f32 = -5.0;

/// Turned farther than this from the driver's heading, in degrees, a copy is turned to it. Less
/// is left to its wheels.
pub(super) const TURN_DEAD_BAND: f32 = 4.5;
/// Pitched or rolled farther than this from the driver's, in degrees, a copy is turned upright
/// again (on its roof here while upright there).
pub(super) const TILT_LIMIT: f32 = 15.0;

/// Slower than this, in metres a second, the driver's car is at rest...
pub(super) const AT_REST: f32 = 0.5;
/// ...and a copy this near its place, in metres, is left where it is.
pub(super) const REST_DISTANCE: f32 = 0.3;

/// The copy as this game has it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Seen {
    pub(super) position: [f32; 3],
    /// As the game gives it (see [`degrees`]).
    pub(super) rotation: [f32; 3],
    pub(super) velocity: [f32; 3],
}

/// Why a copy was put in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Snap {
    /// Farther off than the push closes.
    Far,
    /// Through the road.
    Under,
}

impl Snap {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Far => "far off",
            Self::Under => "under the road",
        }
    }
}

/// What a copy is told this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    /// Nothing: it rests where it should.
    Rest,
    /// Given this velocity; with `turn`, turned to the driver's rotation first.
    Push { velocity: [f32; 3], turn: bool },
    /// Put where it should be, turned and moving as the driver's.
    Snap(Snap),
}

/// The game's rotation natives give and take radians (as others found in play, December 2026;
/// ROME VI's earlier notes call them degrees: needs checking in game). A body carries what the game
/// gives; this is the one place that says what that is.
pub(super) const ROTATION_IN_RADIANS: bool = true;

/// `value`, as a body carries a rotation, in degrees.
pub(super) fn degrees(value: f32) -> f32 {
    if ROTATION_IN_RADIANS {
        value.to_degrees()
    } else {
        value
    }
}

/// `value`, as a body carries a rotation, in radians.
pub(super) fn radians(value: f32) -> f32 {
    if ROTATION_IN_RADIANS {
        value
    } else {
        value.to_radians()
    }
}

/// Half a turn and a whole turn, in degrees.
const HALF_TURN: f32 = 180.0;
const FULL_TURN: f32 = 360.0;

/// The smallest turn from `from` to `to`, in degrees, within ±180.
pub(super) fn turn_between(from: f32, to: f32) -> f32 {
    (degrees(to) - degrees(from) + HALF_TURN).rem_euclid(FULL_TURN) - HALF_TURN
}

/// How far a copy may be from where it should be at `speed` before it is put there.
pub(super) fn snap_distance(speed: f32) -> f32 {
    SNAP_BASE + SNAP_PER_SPEED * if speed.is_finite() { speed.abs() } else { 0.0 }
}

fn length(vector: [f32; 3]) -> f32 {
    vector.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// The copy's turn is off the driver's: its heading beyond [`TURN_DEAD_BAND`], or its pitch or
/// roll beyond [`TILT_LIMIT`].
pub(super) fn turned_off(seen: [f32; 3], wanted: [f32; 3]) -> bool {
    turn_between(seen[2], wanted[2]).abs() > TURN_DEAD_BAND
        || turn_between(seen[0], wanted[0]).abs() > TILT_LIMIT
        || turn_between(seen[1], wanted[1]).abs() > TILT_LIMIT
}

/// What the push adds across: the gap closed at [`CLOSE_RATE`], at most what `speed` allows.
fn correction(gap: [f32; 2], speed: f32) -> [f32; 2] {
    let wanted = [gap[0] * CLOSE_RATE, gap[1] * CLOSE_RATE];
    let most = (CORRECTION_BASE + CORRECTION_PER_SPEED * speed).min(CORRECTION_MOST);
    let size = wanted[0].hypot(wanted[1]);
    let scale = if size > most { most / size } else { 1.0 };
    [wanted[0] * scale, wanted[1] * scale]
}

/// The copy's vertical speed: its own while its wheels carry it, else the driver's plus what
/// closes the height.
fn vertical(seen: &Seen, wanted: &Body, rise: f32, across_speed: f32) -> f32 {
    let driver = wanted.velocity[2];
    let climb = CLIMB_BASE + CLIMB_PER_SPEED * across_speed;
    if rise.abs() < GROUNDED_HEIGHT && driver.abs() < climb {
        seen.velocity[2].clamp(driver - OWN_VERTICAL_SPREAD, driver + OWN_VERTICAL_SPREAD)
    } else {
        driver + (rise * CLOSE_RATE).clamp(-HEIGHT_CORRECTION_MOST, HEIGHT_CORRECTION_MOST)
    }
}

/// What a copy on the ground (`seen`) is told to follow the played-back body (`wanted`).
pub(super) fn ground(seen: &Seen, wanted: &Body) -> Step {
    let gap: [f32; 3] = std::array::from_fn(|i| wanted.position[i] - seen.position[i]);
    let speed = length(wanted.velocity);
    if length(gap) > snap_distance(speed) {
        return Step::Snap(Snap::Far);
    }
    let across = gap[0].hypot(gap[1]);
    if gap[2] > UNDER_DEPTH && across < UNDER_ACROSS && seen.velocity[2] < UNDER_FALLING {
        return Step::Snap(Snap::Under);
    }
    let turn = turned_off(seen.rotation, wanted.rotation);
    if speed < AT_REST && length(gap) < REST_DISTANCE && !turn {
        return Step::Rest;
    }
    let across_speed = wanted.velocity[0].hypot(wanted.velocity[1]);
    let [x, y] = correction([gap[0], gap[1]], across_speed);
    Step::Push {
        velocity: [
            wanted.velocity[0] + x,
            wanted.velocity[1] + y,
            vertical(seen, wanted, gap[2], across_speed),
        ],
        turn,
    }
}

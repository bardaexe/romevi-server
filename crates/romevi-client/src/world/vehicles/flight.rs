// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How a copy of a helicopter or a plane follows its pilot: an aircraft has no road under it, so
//! it is pushed on all three axes, holds up its own weight, and is turned to its pilot's whole
//! rotation by spinning it there (or turned at once when far off). Landed and still, it is left to
//! the ground ([`fly`], pure). And every vehicle copy in the flight recorder: before it is moved
//! after the views, where the game had it (read only when a sample is due, [`observe`]).

use std::time::Instant;

use romevi_session::entity::{self, Body};
use serde_json::{Value, json};

use crate::game::Game;
use crate::game::motion::distance;
use crate::game::native;
use crate::platform::recorder::{self, Sample, Track};

use super::push::{Seen, Snap};
use super::turn::Turn;

/// A copy the game had farther than this (metres) from where the views want it is counted as
/// snapped when it is put there: more than a fast car covers in a slow frame.
pub(super) const SNAP_DISTANCE: f32 = 10.0;

/// Farther than this from its pilot's place, in metres, a copy is put there.
pub(super) const AIR_SNAP: f32 = 30.0;
/// What share of the gap the push closes each second...
pub(super) const AIR_CLOSE_RATE: f32 = 1.6;
/// ...adding at most this many metres a second.
pub(super) const AIR_CORRECTION_MOST: f32 = 25.0;
/// Turned farther than this from its pilot's rotation, in degrees, a copy is turned at once; less
/// is closed by spinning it.
pub(super) const AIR_TURN_AT_ONCE: f32 = 10.0;
/// The spin closes the gap in about this many seconds...
const SPIN_SECONDS: f32 = 0.15;
/// ...turning at most this many radians a second.
const SPIN_MOST: f32 = 4.0;
/// Still: its pilot slower than this (metres a second), the copy within [`STILL_DISTANCE`]
/// metres and [`STILL_DEGREES`] of its place is not touched: the ground or the water holds it.
pub(super) const STILL_SPEED: f32 = 0.6;
const STILL_DISTANCE: f32 = 0.4;
const STILL_DEGREES: f32 = 3.0;
/// The game's gravity, in metres a second squared: what a flying copy's weight takes off its
/// velocity each frame, given back in the push.
pub(super) const GRAVITY: f32 = 9.81;
/// The longest frame whose weight is given back, in seconds (a stall is not a fall).
const LONGEST_FRAME: f32 = 0.1;

/// What a flying copy is told this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct AirStep {
    /// Put where its pilot is (turned and moving as its pilot).
    pub(super) snap: Option<Snap>,
    /// Turn it to its pilot's rotation at once.
    pub(super) turn: bool,
    /// Spin it (radians a second about the world's axes).
    pub(super) spin: Option<[f32; 3]>,
    pub(super) velocity: Option<[f32; 3]>,
}

fn length(vector: [f32; 3]) -> f32 {
    vector.iter().map(|v| v * v).sum::<f32>().sqrt()
}

/// What a flying copy (`seen`) is told to follow its pilot's played-back body (`wanted`), `frame`
/// seconds after the last frame.
pub(super) fn fly(seen: &Seen, wanted: &Body, frame: f32) -> AirStep {
    let gap: [f32; 3] = std::array::from_fn(|i| wanted.position[i] - seen.position[i]);
    let off = length(gap);
    if off > AIR_SNAP {
        return AirStep {
            snap: Some(Snap::Far),
            ..AirStep::default()
        };
    }
    let (now, want) = (
        Turn::from_body(seen.rotation),
        Turn::from_body(wanted.rotation),
    );
    let apart = now.degrees_to(want);
    let still = length(wanted.velocity) < STILL_SPEED;
    if still && off < STILL_DISTANCE && apart < STILL_DEGREES {
        return AirStep::default();
    }
    let turn = apart > AIR_TURN_AT_ONCE;
    let spin = if turn {
        [0.0; 3]
    } else {
        let (axis, angle) = now.axis_angle_to(want);
        let rate = (angle / SPIN_SECONDS).min(SPIN_MOST);
        axis.map(|v| v * rate)
    };
    let scale = (AIR_CORRECTION_MOST / (off * AIR_CLOSE_RATE).max(f32::EPSILON)).min(1.0);
    let mut velocity: [f32; 3] =
        std::array::from_fn(|i| wanted.velocity[i] + gap[i] * AIR_CLOSE_RATE * scale);
    if !still {
        // Its weight pulls it down until the next frame; landed, the ground holds it instead.
        velocity[2] += GRAVITY * frame.clamp(0.0, LONGEST_FRAME);
    }
    AirStep {
        snap: None,
        turn,
        spin: Some(spin),
        velocity: Some(velocity),
    }
}

/// The recorder's sample of the copy `vehicle` of `shared`, which is about to be moved after the
/// views: `told` is what it is told this frame, in a word, and `snapped` whether it is put in
/// place by force; none when it is put in place each frame, then counted as snapped farther than
/// [`SNAP_DISTANCE`] off.
pub(super) fn observe(
    game: &Game,
    vehicle: &Value,
    shared: &entity::Shared,
    told: &'static str,
    snapped: Option<bool>,
) {
    let now = Instant::now();
    let track = Track::Vehicle(shared.id.get());
    if !recorder::due(track, now) {
        return;
    }
    let actual = game.vector(
        native!("GET_ENTITY_COORDS"),
        &[vehicle.clone(), json!(true)],
    );
    let wanted = shared.body.position;
    recorder::record(
        track,
        Sample {
            at: now,
            wanted,
            heading: shared.body.heading(),
            actual,
            facing: None,
            age: None,
            told,
            snapped: snapped
                .unwrap_or_else(|| actual.is_some_and(|at| distance(at, wanted) > SNAP_DISTANCE)),
        },
    );
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The known paths: where every walker, runner, car and shared pedestrian is at any moment, so
//! what a server passes on can be held against what was true.

use std::f32::consts::{PI, TAU};

use romevi_link::headless::route::heading_of;

/// A walk, and a sprint, in metres a second.
const WALK: f32 = 1.5;
const SPRINT: f32 = 6.5;
/// A car's speed, in metres a second: 20 ms of error are half a metre.
const DRIVE: f32 = 25.0;
/// The curves' radii, in metres.
const WALK_RADIUS: f32 = 10.0;
const SPRINT_RADIUS: f32 = 12.0;
const DRIVE_RADIUS: f32 = 90.0;
/// A runner sprints this long, then stands this long, in seconds.
const SPRINTS: f32 = 6.0;
const STANDS: f32 = 2.0;
/// Milliseconds a second.
const MILLIS: f64 = 1000.0;

/// How something moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moves {
    Walks,
    /// Sprints round a tight curve, stops dead, and goes back the way it came.
    Runs,
    Drives,
}

/// Where something is and how it moves: metres, radians (the game's heading), metres a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub at: [f32; 3],
    pub heading: f32,
    pub velocity: [f32; 3],
}

/// One thing's way: how, from where, since when (milliseconds of the tool's clock).
#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub moves: Moves,
    pub from: [f32; 3],
    pub since: f64,
}

impl Way {
    /// Where it is at `ms`.
    pub fn at(&self, ms: f64) -> Spot {
        let seconds = ((ms - self.since) / MILLIS).max(0.0) as f32;
        match self.moves {
            Moves::Walks => self.round(WALK_RADIUS, WALK, WALK * seconds),
            Moves::Drives => self.round(DRIVE_RADIUS, DRIVE, DRIVE * seconds),
            Moves::Runs => {
                let round = SPRINTS + STANDS;
                let (whole, part) = ((seconds / round).floor(), seconds % round);
                let (out, running) = (whole % 2.0 == 0.0, part < SPRINTS);
                let gone = SPRINT * part.min(SPRINTS);
                // Out on even rounds, back the same way on odd ones.
                let gone = if out { gone } else { SPRINT * SPRINTS - gone };
                let speed = match (running, out) {
                    (false, _) => 0.0,
                    (true, true) => SPRINT,
                    (true, false) => -SPRINT,
                };
                self.round(SPRINT_RADIUS, speed, gone)
            }
        }
    }

    /// `gone` metres round a circle of `radius` that starts at `from`, at `speed`.
    fn round(&self, radius: f32, speed: f32, gone: f32) -> Spot {
        let (sin, cos) = (PI + (gone / radius) % TAU).sin_cos();
        let at = [
            self.from[0] + radius + radius * cos,
            self.from[1] + radius * sin,
            self.from[2],
        ];
        let velocity = [-speed * sin, speed * cos, 0.0];
        // Standing, it faces the way it would set out.
        let heading = heading_of(velocity)
            .or_else(|| heading_of([-sin, cos, 0.0]))
            .unwrap_or(0.0);
        Spot {
            at,
            heading,
            velocity,
        }
    }
}

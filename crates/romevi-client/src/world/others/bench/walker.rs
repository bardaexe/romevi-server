// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped as the game was recorded to walk one (the owner's flight recorder, 25 December 2026):
//! told to walk from standing it stays a quarter of a second, then gains about 6.5 m/s every
//! second up to its gait's speed; put somewhere it stands again. Near its goal it slows, and it
//! goes where it faces, so a ped turned by something else while it walks circles its goal. Told
//! to stand it runs on while it slows (seen in the game the same day: up to 1.8 m).

use std::f32::consts::{PI, TAU};

/// Seconds from a walking task to the first step.
const FIRST_STEP: f32 = 0.25;
/// Metres a second gained every second.
const GAINS: f32 = 6.5;
/// Metres a second lost every second once it is told to stand.
const LOSES: f32 = 9.0;
/// The top speed at a walk, a run and a sprint.
const TOP: [f32; 3] = [1.5, 4.3, 7.2];
/// Radians a second it turns while walking and while it ends a task.
const TURNS: f32 = 5.0;
/// Within this of its goal it creeps, at this speed.
const CREEP_WITHIN: f32 = 1.0;
const CREEP: f32 = 0.7;

/// The share of the way to the ground the game puts the feet in a sixtieth of a second, and how
/// far off the ground it still does.
const SETTLES: f32 = 0.4;
const SETTLES_WITHIN: f32 = 0.5;

/// How far one brought somewhere sinks in a frame, in metres.
const SINKS: f32 = 0.006;

/// The game moves a ped it takes less care of only every so many frames, for all of them at once.
const SKIPS: u32 = 6;

/// Metres a second gained every second by one that runs against being held, and the most.
const CLIMBS: f32 = 5.0;
const CLIMBS_TO: f32 = 10.0;

/// How it stops when told to stand after a run (all three measured in the game).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Stops {
    /// It slows down.
    #[default]
    Slowing,
    /// It gets faster against being held.
    Climbing,
    /// It runs on, and is moved every [`SKIPS`] frames only.
    Leaping,
}

/// A walking task.
#[derive(Clone, Copy, Debug)]
pub(super) struct Task {
    pub to: [f32; 3],
    /// 1 a walk, 2 a run, 3 a sprint.
    pub speed: f32,
    /// The heading to end with, in radians.
    pub heading: f32,
    pub radius: f32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Ped {
    pub at: [f32; 3],
    /// Radians, 0 to a whole turn, as the game's native gives it.
    pub facing: f32,
    speed: f32,
    standing: f32,
    task: Option<Task>,
    pub stops: Stops,
    skipped: (u32, f32),
}

/// The short way from `from` to `to`.
pub(super) fn turn(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

impl Ped {
    /// Put by force: it stands.
    pub(super) fn put(&mut self, at: [f32; 3], heading: f32) {
        (self.at, self.speed, self.standing) = (at, 0.0, 0.0);
        self.face(heading);
    }

    /// Brought somewhere as it is: it keeps its stride.
    pub(super) fn bring(&mut self, at: [f32; 3]) {
        self.at = at;
    }

    pub(super) fn face(&mut self, heading: f32) {
        self.facing = heading.rem_euclid(TAU);
    }

    pub(super) fn walk(&mut self, task: Task) {
        self.task = Some(task);
    }

    pub(super) fn stand(&mut self) {
        self.task = None;
    }

    /// The game puts the feet on the `ground`: up at once, down by its weight. One `brought`
    /// somewhere this frame hardly falls (seen in the game: 4 to 9 mm a frame).
    pub(super) fn settle(&mut self, ground: f32, brought: bool, dt: f32) {
        let off = ground - self.at[2];
        if brought && off < 0.0 {
            self.at[2] += off.max(-SINKS);
            return;
        }
        if off.abs() < SETTLES_WITHIN {
            self.at[2] += off * (1.0 - (1.0 - SETTLES).powf(dt * 60.0));
        }
    }

    /// Stopped outright.
    pub(super) fn halt(&mut self) {
        (self.task, self.speed) = (None, 0.0);
    }

    /// One frame of the game, `dt` seconds.
    pub(super) fn frame(&mut self, dt: f32) {
        let mut dt = dt;
        if self.stops == Stops::Leaping {
            self.skipped = (self.skipped.0 + 1, self.skipped.1 + dt);
            if self.skipped.0 < SKIPS {
                return;
            }
            dt = std::mem::take(&mut self.skipped).1;
        }
        let Some(task) = self.task else {
            self.standing = 0.0;
            self.speed = match self.stops {
                Stops::Slowing => (self.speed - LOSES * dt).max(0.0),
                Stops::Climbing if self.speed > 0.0 => (self.speed + CLIMBS * dt).min(CLIMBS_TO),
                Stops::Climbing | Stops::Leaping => self.speed,
            };
            self.stride(dt);
            return;
        };
        let way = [task.to[0] - self.at[0], task.to[1] - self.at[1]];
        let left = way[0].hypot(way[1]);
        if left <= task.radius {
            self.speed = 0.0;
            let off = turn(self.facing, task.heading);
            self.face(self.facing + off.clamp(-TURNS * dt, TURNS * dt));
            if off.abs() <= TURNS * dt {
                self.task = None;
            }
            return;
        }
        let off = turn(self.facing, (-way[0]).atan2(way[1]));
        self.face(self.facing + off.clamp(-TURNS * dt, TURNS * dt));
        self.standing += dt;
        if self.standing > FIRST_STEP {
            let top = TOP[(task.speed as usize).clamp(1, TOP.len()) - 1];
            let top = if left < CREEP_WITHIN { CREEP } else { top };
            self.speed = (self.speed + GAINS * dt).min(top);
        }
        self.stride(dt);
    }

    /// The way its legs take it in a frame.
    fn stride(&mut self, dt: f32) {
        self.at[0] -= self.facing.sin() * self.speed * dt;
        self.at[1] += self.facing.cos() * self.speed * dt;
    }
}

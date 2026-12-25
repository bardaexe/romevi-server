// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped as the game was recorded to walk one (the owner's flight recorder, 25 December 2026):
//! told to walk from standing it stays a quarter of a second, then gains about 6.5 m/s every
//! second up to its gait's speed; put somewhere it stands again. Near its goal it slows, and it
//! goes where it faces, so a ped turned by something else while it walks circles its goal.

use std::f32::consts::{PI, TAU};

/// Seconds from a walking task to the first step.
const FIRST_STEP: f32 = 0.25;
/// Metres a second gained every second.
const GAINS: f32 = 6.5;
/// The top speed at a walk, a run and a sprint.
const TOP: [f32; 3] = [1.5, 4.3, 7.2];
/// Radians a second it turns while walking and while it ends a task.
const TURNS: f32 = 5.0;
/// Within this of its goal it creeps, at this speed.
const CREEP_WITHIN: f32 = 1.0;
const CREEP: f32 = 0.7;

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

    /// One frame of the game, `dt` seconds.
    pub(super) fn frame(&mut self, dt: f32) {
        let Some(task) = self.task else {
            (self.speed, self.standing) = (0.0, 0.0);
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
        self.at[0] -= self.facing.sin() * self.speed * dt;
        self.at[1] += self.facing.cos() * self.speed * dt;
    }
}

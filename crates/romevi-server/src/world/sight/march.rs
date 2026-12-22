// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ray through the baked map: tile by tile, then, in a tile that may block it, column by
//! column. A ray is blocked where it runs more than [`BEDROCK_SLACK`] below a column's bedrock,
//! or where it crosses a face whose wall bit is set. A tile without walls whose highest bedrock
//! the ray stays above is crossed whole, with the same answer as column by column.
use romevi_session::occlusion::{CELL, COLUMNS, TILE};

use super::map::{Column, Face, Map, layer_of};

/// How far below a column's bedrock a ray may run before it is blocked, in metres: the bake's
/// rays and the server's eye are not exact.
pub(crate) const BEDROCK_SLACK: f32 = 0.5;
/// The most steps one walk takes: far more than a ray across the whole map needs.
const MAX_STEPS: usize = 1 << 16;

/// The segment, from the map's origin.
struct Ray {
    start: [f32; 3],
    along: [f32; 3],
}

impl Ray {
    fn at(&self, t: f32) -> [f32; 3] {
        [0, 1, 2].map(|axis| self.start[axis] + self.along[axis] * t)
    }

    /// Its lowest height between `t0` and `t1`.
    fn lowest(&self, t0: f32, t1: f32) -> f32 {
        self.at(t0)[2].min(self.at(t1)[2])
    }
}

/// One square of a walk: which, from when to when, and which axis it is left by (none for the
/// last).
struct Step {
    square: (i32, i32),
    from: f32,
    to: f32,
    exit: Option<usize>,
}

/// A walk over squares of `side` metres along a ray's x and y, from `t` to `end`.
struct Walk {
    square: [i32; 2],
    step: [i32; 2],
    next: [f32; 2],
    delta: [f32; 2],
    t: f32,
    end: f32,
    steps: usize,
    done: bool,
}

impl Walk {
    /// From `start` to `end` of `ray`, starting in the square `start` is in, kept within
    /// `within` (low and high squares) when given.
    fn new(ray: &Ray, side: f32, (start, end): (f32, f32), within: Option<[[i32; 2]; 2]>) -> Self {
        let at = ray.at(start);
        let mut walk = Self {
            square: [0; 2],
            step: [0; 2],
            next: [f32::INFINITY; 2],
            delta: [f32::INFINITY; 2],
            t: start,
            end,
            steps: 0,
            done: false,
        };
        for axis in 0..2 {
            let along = ray.along[axis];
            let mut square = (at[axis] / side).floor() as i32;
            if along < 0.0 && at[axis] / side == square as f32 && start > 0.0 {
                square -= 1;
            }
            if let Some([low, high]) = within {
                square = square.clamp(low[axis], high[axis]);
            }
            walk.square[axis] = square;
            if along != 0.0 {
                let forward = along > 0.0;
                walk.step[axis] = if forward { 1 } else { -1 };
                let boundary = (square + i32::from(forward)) as f32 * side;
                walk.next[axis] = (boundary - ray.start[axis]) / along;
                walk.delta[axis] = side / along.abs();
            }
        }
        walk
    }
}

impl Iterator for Walk {
    type Item = Step;

    fn next(&mut self) -> Option<Step> {
        if self.done {
            return None;
        }
        let axis = usize::from(self.next[1] < self.next[0]);
        let crossing = self.next[axis];
        let square = (self.square[0], self.square[1]);
        self.steps += 1;
        if crossing >= self.end || self.steps >= MAX_STEPS {
            self.done = true;
            return Some(Step {
                square,
                from: self.t,
                to: self.end,
                exit: None,
            });
        }
        let step = Step {
            square,
            from: self.t,
            to: crossing.max(self.t),
            exit: Some(axis),
        };
        self.t = step.to;
        self.square[axis] += self.step[axis];
        self.next[axis] += self.delta[axis];
        Some(step)
    }
}

impl Map {
    /// Whether the map blocks the segment from `from` to `to`.
    pub(crate) fn blocked(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        self.march(from, to, true)
    }

    /// The same, column by column everywhere: what tile skipping must agree with.
    #[cfg(test)]
    pub(crate) fn blocked_column_by_column(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        self.march(from, to, false)
    }

    fn march(&self, from: [f32; 3], to: [f32; 3], skip: bool) -> bool {
        let start = [from[0] - self.origin[0], from[1] - self.origin[1], from[2]];
        let along = [0, 1, 2].map(|axis| to[axis] - from[axis]);
        if !start.iter().chain(&along).all(|c| c.is_finite()) {
            return false;
        }
        let ray = Ray { start, along };
        for step in Walk::new(&ray, TILE, (0.0, 1.0), None) {
            let tile = step.square;
            let open = self.tile(tile).is_none()
                || skip
                    && self.layers(tile).is_empty()
                    && ray.lowest(step.from, step.to) >= self.highest(tile) - BEDROCK_SLACK;
            if !open && self.columns_blocked(&ray, &step) {
                return true;
            }
            if step
                .exit
                .is_some_and(|axis| self.crossing_blocked(&ray, axis, step.to))
            {
                return true;
            }
        }
        false
    }

    /// Whether the ray is blocked in tile `tile`'s columns between its entry and exit.
    fn columns_blocked(&self, ray: &Ray, tile: &Step) -> bool {
        let side = COLUMNS as i32;
        let low = [tile.square.0 * side, tile.square.1 * side];
        let high = [low[0] + side - 1, low[1] + side - 1];
        let layers = self.layers(tile.square);
        for step in Walk::new(ray, CELL, (tile.from, tile.to), Some([low, high])) {
            let column = step.square;
            if self
                .bedrock(column)
                .is_some_and(|bedrock| ray.lowest(step.from, step.to) < bedrock - BEDROCK_SLACK)
            {
                return true;
            }
            if !layers.is_empty() && self.tops_blocked(ray, column, &step, &layers) {
                return true;
            }
            if step
                .exit
                .is_some_and(|axis| self.crossing_blocked(ray, axis, step.to))
            {
                return true;
            }
        }
        false
    }

    /// Whether the ray crosses a set top face in `column` while it is there.
    fn tops_blocked(
        &self,
        ray: &Ray,
        column: Column,
        step: &Step,
        layers: &std::ops::Range<i32>,
    ) -> bool {
        let (z0, z1) = (ray.at(step.from)[2], ray.at(step.to)[2]);
        let (low, high) = (z0.min(z1), z0.max(z1));
        // Boundary k (at k * CELL up) is the top face of layer k - 1.
        let first = ((low / CELL).floor() as i32 + 1).max(layers.start + 1);
        let last = ((high / CELL).ceil() as i32 - 1).min(layers.end);
        (first..=last).any(|boundary| {
            let height = boundary as f32 * CELL;
            low < height && height < high && self.face(Face::Top, column, boundary - 1)
        })
    }

    /// Whether the face the ray crosses at `t` along `axis` (0 x, 1 y) blocks.
    fn crossing_blocked(&self, ray: &Ray, axis: usize, t: f32) -> bool {
        let at = ray.at(t);
        let boundary = (at[axis] / CELL).round() as i32;
        let across = ((at[1 - axis]) / CELL).floor() as i32;
        let layer = layer_of(at[2]);
        let (face, column) = if axis == 0 {
            (Face::East, (boundary - 1, across))
        } else {
            (Face::North, (across, boundary - 1))
        };
        self.face(face, column, layer)
    }
}

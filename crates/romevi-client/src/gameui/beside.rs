// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where an interaction stands beside a thing, and how far that is.

/// How far out of a vehicle's side its options stand, clear of its body.
const CLEAR_OF_THE_SIDE: f32 = 0.15;

pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let difference = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (difference[0] * difference[0] + difference[1] * difference[1] + difference[2] * difference[2])
        .sqrt()
}

/// The middle of the side of `body` (the low and the high corner) that `player` stands at: in the middle of
/// a vehicle its options would be behind its own body, where the game shows none.
pub(super) fn side([low, high]: [[f32; 3]; 2], player: [f32; 3]) -> [f32; 3] {
    let middle = |axis: usize| (low[axis] + high[axis]) / 2.0;
    let half = |axis: usize| ((high[axis] - low[axis]) / 2.0).max(f32::EPSILON);
    let out = |axis: usize| (player[axis] - middle(axis)) / half(axis);
    let axis = usize::from(out(0).abs() < out(1).abs());
    let mut place = [middle(0), middle(1), middle(2)];
    place[axis] += (half(axis) + CLEAR_OF_THE_SIDE).copysign(out(axis));
    place
}

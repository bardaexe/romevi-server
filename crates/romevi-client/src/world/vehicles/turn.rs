// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rotations as unit quaternions, for turning a flying copy towards its pilot's whole rotation:
//! how far apart two rotations are and the spin that closes the gap, the same through banks,
//! loops and a helicopter on its side, where angles one by one go wrong.

use super::push::radians;

/// A unit quaternion: `x`, `y`, `z` the axis scaled by the sine of half the angle, `w` its cosine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Turn {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

impl Turn {
    const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// Half `angle` radians about the axis `(x, y, z)` (a unit vector).
    fn about(axis: [f32; 3], angle: f32) -> Self {
        let (sin, cos) = (angle / 2.0).sin_cos();
        Self::new(axis[0] * sin, axis[1] * sin, axis[2] * sin, cos)
    }

    /// A rotation as a body carries it (pitch about x, roll about y, heading about z), in the
    /// game's rotation order 2: the heading first, then the pitch, then the roll.
    pub(super) fn from_body(rotation: [f32; 3]) -> Self {
        let pitch = Self::about([1.0, 0.0, 0.0], radians(rotation[0]));
        let roll = Self::about([0.0, 1.0, 0.0], radians(rotation[1]));
        let heading = Self::about([0.0, 0.0, 1.0], radians(rotation[2]));
        heading.then(pitch).then(roll)
    }

    /// `self` followed by `next` turned in `self`'s frame (the product `self * next`).
    fn then(self, next: Self) -> Self {
        let (a, b) = (self, next);
        Self::new(
            a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        )
    }

    fn inverse(self) -> Self {
        Self::new(-self.x, -self.y, -self.z, self.w)
    }

    /// The angle between two rotations, in degrees (0 to 180).
    pub(super) fn degrees_to(self, other: Self) -> f32 {
        // Through the vector part of the gap, not acos of a dot product: that
        // reads a rotation to itself as a fraction of a degree off.
        let gap = other.then(self.inverse());
        let sine = (gap.x * gap.x + gap.y * gap.y + gap.z * gap.z).sqrt();
        (2.0 * sine.atan2(gap.w.abs())).to_degrees()
    }

    /// The world axis and angle (radians, 0 to π) that turn `self` into `other`.
    pub(super) fn axis_angle_to(self, other: Self) -> ([f32; 3], f32) {
        let mut gap = other.then(self.inverse());
        if gap.w < 0.0 {
            // The shorter way round.
            gap = Self::new(-gap.x, -gap.y, -gap.z, -gap.w);
        }
        let sine = (gap.x * gap.x + gap.y * gap.y + gap.z * gap.z).sqrt();
        let angle = 2.0 * sine.atan2(gap.w);
        if sine < f32::EPSILON {
            return ([0.0; 3], 0.0);
        }
        ([gap.x / sine, gap.y / sine, gap.z / sine], angle)
    }
}

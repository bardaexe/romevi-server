// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A rotation between two samples' rotations, blended as one whole rotation along the shortest
//! way (a spherical blend of unit quaternions), not pitch, roll and heading one by one.
//!
//! The game gives a rotation as three angles in its rotation order 2 (pitch about x, roll about
//! y, heading about z; applied roll first, then pitch, then heading), with the pitch kept within
//! ±90°. Over a loop's top or through a hard bank its heading and roll jump by half a turn while
//! the attitude hardly changes: blended angle by angle, the copy would swing round sideways in
//! between. Blended as one rotation it turns the short way the pilot did.

use crate::entity::{FULL_TURN_DEGREES, HALF_TURN_DEGREES};

/// Above this dot product two rotations are so close that a straight blend, normalised, is as
/// good as the spherical one and avoids dividing by a sine near 0.
const NEARLY_SAME: f32 = 0.9995;
/// Below this cosine of the pitch, the nose points (nearly) straight up or down: heading and
/// roll then turn about the same axis, so the roll is taken as 0 and the heading carries both.
const STRAIGHT_UP: f32 = 1e-4;

/// `a`'s rotation turned `t` (0 to 1) of the shortest way to `b`'s: three angles in degrees,
/// pitch, roll and heading in the game's rotation order 2. The ends are `a` and `b` as given.
pub(super) fn blend_rotation(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    Quaternion::from_body(a)
        .slerp(Quaternion::from_body(b), t)
        .to_body()
}

/// Most of a turn a rotation is carried on by, in the turns between its last two samples.
const MOST_TURNS_ON: f32 = 4.0;

/// `b`'s rotation turned on, as it turned from `a`'s to it: by `share` of that turn.
pub(super) fn turned_on(a: [f32; 3], b: [f32; 3], share: f32) -> [f32; 3] {
    if a == b || share <= 0.0 {
        return b;
    }
    Quaternion::from_body(a)
        .slerp(Quaternion::from_body(b), 1.0 + share.min(MOST_TURNS_ON))
        .to_body()
}

/// A unit quaternion: `x`, `y`, `z` the axis scaled by the sine of half the angle, `w` its cosine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Quaternion {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

impl Quaternion {
    const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// `angle` radians about the unit vector `axis`.
    pub(super) fn about(axis: [f32; 3], angle: f32) -> Self {
        let (sin, cos) = (angle / 2.0).sin_cos();
        Self::new(axis[0] * sin, axis[1] * sin, axis[2] * sin, cos)
    }

    /// A rotation as the game gives it (degrees: pitch, roll, heading; rotation order 2).
    pub(super) fn from_body(rotation: [f32; 3]) -> Self {
        let pitch = Self::about([1.0, 0.0, 0.0], rotation[0].to_radians());
        let roll = Self::about([0.0, 1.0, 0.0], rotation[1].to_radians());
        let heading = Self::about([0.0, 0.0, 1.0], rotation[2].to_radians());
        heading.then(pitch).then(roll)
    }

    /// The rotation as the game takes it: degrees, pitch within ±90, roll and heading within
    /// ±180. Read from the rotation's matrix, whose columns are the turned x, y and z axes.
    pub(super) fn to_body(self) -> [f32; 3] {
        let Self { x, y, z, w } = self;
        // The matrix entries the three angles are read from (row, column).
        let m21 = 2.0 * (y * z + w * x);
        let m20 = 2.0 * (x * z - w * y);
        let m22 = 1.0 - 2.0 * (x * x + y * y);
        let cos_pitch = m20.hypot(m22);
        let pitch = m21.atan2(cos_pitch);
        if cos_pitch < STRAIGHT_UP {
            let m00 = 1.0 - 2.0 * (y * y + z * z);
            let m10 = 2.0 * (x * y + w * z);
            return [
                pitch.to_degrees(),
                0.0,
                wrapped(m10.atan2(m00).to_degrees()),
            ];
        }
        let m01 = 2.0 * (x * y - w * z);
        let m11 = 1.0 - 2.0 * (x * x + z * z);
        let roll = (-m20).atan2(m22);
        let heading = (-m01).atan2(m11);
        [
            pitch.to_degrees(),
            wrapped(roll.to_degrees()),
            wrapped(heading.to_degrees()),
        ]
    }

    /// `self` followed by `next` turned in `self`'s frame (the product `self * next`).
    pub(super) fn then(self, next: Self) -> Self {
        let (a, b) = (self, next);
        Self::new(
            a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
            a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        )
    }

    fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z + self.w * other.w
    }

    fn scaled(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by, self.z * by, self.w * by)
    }

    fn plus(self, other: Self) -> Self {
        Self::new(
            self.x + other.x,
            self.y + other.y,
            self.z + other.z,
            self.w + other.w,
        )
    }

    fn normalised(self) -> Self {
        self.scaled(self.dot(self).sqrt().recip())
    }

    /// `t` (0 to 1) of the way from `self` to `other`, the shorter way round; past 1 it turns on.
    pub(super) fn slerp(self, other: Self, t: f32) -> Self {
        let mut dot = self.dot(other);
        let mut other = other;
        if dot < 0.0 {
            // The same rotation with every sign flipped: the other way round is shorter.
            other = other.scaled(-1.0);
            dot = -dot;
        }
        if dot > NEARLY_SAME {
            return self.scaled(1.0 - t).plus(other.scaled(t)).normalised();
        }
        let angle = dot.acos();
        let sine = angle.sin();
        let from_weight = ((1.0 - t) * angle).sin() / sine;
        let to_weight = (t * angle).sin() / sine;
        self.scaled(from_weight).plus(other.scaled(to_weight))
    }

    /// The angle between two rotations, in degrees (0 to 180).
    #[cfg(test)]
    pub(super) fn degrees_to(self, other: Self) -> f32 {
        // Through the vector part of the gap: acos of the dot product reads a rotation to
        // itself as a fraction of a degree off.
        let gap = other.then(Quaternion::new(-self.x, -self.y, -self.z, self.w));
        let sine = (gap.x * gap.x + gap.y * gap.y + gap.z * gap.z).sqrt();
        (2.0 * sine.atan2(gap.w.abs())).to_degrees()
    }
}

/// `degrees` within ±180.
fn wrapped(degrees: f32) -> f32 {
    (degrees + HALF_TURN_DEGREES).rem_euclid(FULL_TURN_DEGREES) - HALF_TURN_DEGREES
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fast roll or loop: degrees a second.
    const RATE: f32 = 200.0;
    /// Seconds between the two samples.
    const GAP: f32 = 0.15;
    /// How far from the true attitude the middle may be, in degrees.
    const TOLERANCE: f32 = 2.5;

    /// How far the blend's middle is from where a copy turning at [`RATE`] about `body_axis`
    /// (in its own frame) from `start` truly is half way between two samples [`GAP`] apart.
    fn middle_off(start: [f32; 3], body_axis: [f32; 3]) -> f32 {
        let length = body_axis.iter().map(|v| v * v).sum::<f32>().sqrt();
        let axis = body_axis.map(|v| v / length);
        let start = Quaternion::from_body(start);
        let at = |seconds: f32| start.then(Quaternion::about(axis, (RATE * seconds).to_radians()));
        let (a, b) = (at(0.0).to_body(), at(GAP).to_body());
        let middle = Quaternion::from_body(blend_rotation(a, b, 0.5));
        middle.degrees_to(at(GAP / 2.0))
    }

    #[test]
    fn angles_read_back_as_the_same_rotation() {
        for rotation in [
            [0.0, 0.0, 0.0],
            [10.0, -20.0, 170.0],
            [-89.0, 179.0, -179.0],
            [45.0, 120.0, 30.0],
            [90.0, 0.0, 60.0],
        ] {
            let turned = Quaternion::from_body(rotation);
            let back = turned.to_body();
            let off = turned.degrees_to(Quaternion::from_body(back));
            assert!(off < 0.01, "{rotation:?} read back as {back:?}: {off}°");
            assert!(back[0].abs() <= 90.0 && back[1].abs() <= 180.0 && back[2].abs() <= 180.0);
        }
    }

    #[test]
    fn a_fast_roll_or_loop_passes_through_the_true_middle() {
        let cases = [
            // A roll through upside down, nose a little up, heading across ±180.
            ([10.0, 160.0, 175.0], [0.0, 1.0, 0.0]),
            // A loop over its top: pitch passes 90°, heading and roll jump half a turn.
            ([75.0, 0.0, 30.0], [1.0, 0.0, 0.0]),
            // A hard banked turn while climbing steeply: pitch and roll at once.
            ([80.0, 70.0, -120.0], [1.0, 1.0, 0.0]),
            // A plane on its side pulling round: its pitch axis points up.
            ([5.0, 90.0, 0.0], [1.0, 0.0, 0.0]),
        ];
        for (start, axis) in cases {
            let off = middle_off(start, axis);
            assert!(off < TOLERANCE, "from {start:?} about {axis:?}: {off}°");
        }
    }

    #[test]
    fn a_plain_heading_turn_blends_as_before() {
        let middle = blend_rotation([0.0, 0.0, 10.0], [0.0, 0.0, 50.0], 0.25);
        assert!(
            middle[0].abs() < 1e-4 && middle[1].abs() < 1e-4,
            "{middle:?}"
        );
        assert!((middle[2] - 20.0).abs() < 1e-3, "{middle:?}");
    }

    #[test]
    fn headings_turn_the_short_way_across_half_a_turn() {
        let middle = blend_rotation([0.0, 0.0, 170.0], [0.0, 0.0, -170.0], 0.5);
        assert!((middle[2].abs() - 180.0).abs() < 1e-3, "{middle:?}");
        let quarter = blend_rotation([0.0, 0.0, -170.0], [0.0, 0.0, 170.0], 0.25);
        assert!((quarter[2] + 175.0).abs() < 1e-3, "{quarter:?}");
    }

    #[test]
    fn the_ends_are_the_samples_as_given() {
        let (a, b) = ([95.0, 3.0, 200.0], [1.0, 2.0, 3.0]);
        assert_eq!(blend_rotation(a, b, 0.0), a);
        assert_eq!(blend_rotation(a, b, 1.0), b);
    }
}

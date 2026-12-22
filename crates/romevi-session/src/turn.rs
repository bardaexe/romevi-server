// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Rotations as the game's script commands take them: degrees of pitch, roll and yaw, rolled
//! first, then pitched, then yawed (rotation order 2, [`crate::entity::Body::rotation`]).

type Matrix = [[f32; 3]; 3];

/// Past this sine of the pitch, up or down, roll and yaw turn about one axis: all of it is yaw.
const UPRIGHT: f32 = 0.999_999;

fn matrix([pitch, roll, yaw]: [f32; 3]) -> Matrix {
    let [(sp, cp), (sr, cr), (sy, cy)] = [pitch, roll, yaw].map(|part| part.to_radians().sin_cos());
    [
        [cy * cr - sy * sp * sr, -sy * cp, cy * sr + sy * sp * cr],
        [sy * cr + cy * sp * sr, cy * cp, sy * sr - cy * sp * cr],
        [-cp * sr, sp, cp * cr],
    ]
}

fn degrees(m: &Matrix) -> [f32; 3] {
    let sine = m[2][1].clamp(-1.0, 1.0);
    let (roll, yaw) = if sine.abs() > UPRIGHT {
        (0.0, m[1][0].atan2(m[0][0]))
    } else {
        ((-m[2][0]).atan2(m[2][2]), (-m[0][1]).atan2(m[1][1]))
    };
    [sine.asin(), roll, yaw].map(f32::to_degrees)
}

/// `v`, in the frame of something turned `rotation`, along the axes that is turned in.
pub fn turned(v: [f32; 3], rotation: [f32; 3]) -> [f32; 3] {
    matrix(rotation).map(|row| row.iter().zip(v).map(|(a, b)| a * b).sum())
}

/// The rotation of something turned `inner` in the frame of something turned `outer`.
pub fn both(outer: [f32; 3], inner: [f32; 3]) -> [f32; 3] {
    let (a, b) = (matrix(outer), matrix(inner));
    degrees(&std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|k| a[row][k] * b[k][column]).sum())
    }))
}

/// A unit quaternion (`x`, `y`, `z`, `w`) as a rotation.
pub fn of_quaternion([x, y, z, w]: [f32; 4]) -> [f32; 3] {
    let twice = |a: f32, b: f32| 2.0 * a * b;
    degrees(&[
        [
            1.0 - twice(y, y) - twice(z, z),
            twice(x, y) - twice(w, z),
            twice(x, z) + twice(w, y),
        ],
        [
            twice(x, y) + twice(w, z),
            1.0 - twice(x, x) - twice(z, z),
            twice(y, z) - twice(w, x),
        ],
        [
            twice(x, z) - twice(w, y),
            twice(y, z) + twice(w, x),
            1.0 - twice(x, x) - twice(y, y),
        ],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
    }

    #[test]
    fn a_rotation_turns_the_front_the_right_and_the_roof_as_the_game_does() {
        let (right, front, up) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        // Yawed a quarter, the front points west; pitched, to the sky; rolled, the roof is right.
        assert!(near(turned(front, [0.0, 0.0, 90.0]), [-1.0, 0.0, 0.0]));
        assert!(near(turned(front, [90.0, 0.0, 0.0]), up));
        assert!(near(turned(up, [0.0, 90.0, 0.0]), right));
    }

    #[test]
    fn two_rotations_are_one_and_a_quaternion_is_read_back() {
        for (outer, inner) in [
            ([0.0, 0.0, 90.0], [10.0, 20.0, 30.0]),
            ([35.0, -20.0, 170.0], [-60.0, 5.0, -100.0]),
        ] {
            let v = [0.3, -1.2, 2.0];
            let whole = turned(v, both(outer, inner));
            assert!(near(whole, turned(turned(v, inner), outer)), "{whole:?}");
        }
        // A quarter about each axis.
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let about = |axis: usize| {
            let mut q = [0.0, 0.0, 0.0, half];
            q[axis] = half;
            of_quaternion(q)
        };
        assert!(near(about(1), [0.0, 90.0, 0.0]));
        assert!(near(about(2), [0.0, 0.0, 90.0]));
        let [pitch, roll, yaw] = about(0);
        assert!((pitch - 90.0).abs() < 0.1 && (roll, yaw) == (0.0, 0.0));
    }
}

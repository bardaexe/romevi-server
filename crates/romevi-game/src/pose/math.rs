// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/pose.rs` (`mul`, `conj`, `turn`, `unit`, `valid_joint`, `local`,
// `blend_rotation`). Changed by the ROME VI contributors, 2026: named constants for the
// tolerances, a place is three numbers, and tests.

//! Turns and places of bones: a bone against its parent, and going from one turn to another.
//!
//! A turn is a rotation `[x, y, z, w]`; a place is `[x, y, z]` in metres.

/// A rotation whose squared length is outside this range is not one: an unset slot or a bone
/// the game left half written.
pub const UNIT_RANGE: std::ops::Range<f32> = 0.8..1.2;
/// Below this length, a blend of two turns is too short to make a unit of: the second is taken.
const SHORTEST_BLEND: f32 = 0.001;

/// One rotation after another: `a` applied to `b`.
pub fn mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// The rotation back (the inverse of a unit rotation).
pub fn conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

/// `v` turned by `q`.
pub fn turn(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let r = mul(mul(q, [v[0], v[1], v[2], 0.0]), conj(q));
    [r[0], r[1], r[2]]
}

/// `q` made of unit length, or none when it is too far from one to be a rotation. Turning back
/// by the conjugate of a rotation that is not a unit would also scale what it turns.
pub fn unit(q: [f32; 4]) -> Option<[f32; 4]> {
    let squared = q.iter().map(|part| part * part).sum::<f32>();
    UNIT_RANGE.contains(&squared).then(|| {
        let length = squared.sqrt();
        q.map(|part| part / length)
    })
}

/// Whether a bone's turn is a rotation and its place a place.
pub fn valid_joint(rotation: [f32; 4], place: [f32; 3]) -> bool {
    unit(rotation).is_some() && place.iter().all(|axis| axis.is_finite())
}

/// `child` against `parent` (each a turn and a place in the body's space): the child's turn and
/// place as the parent sees them. A parent that is no rotation gives nothing (all zeros).
pub fn local(
    (parent_turn, parent_place): ([f32; 4], [f32; 3]),
    (child_turn, child_place): ([f32; 4], [f32; 3]),
) -> ([f32; 4], [f32; 3]) {
    let Some(back) = unit(parent_turn).map(conj) else {
        return ([0.0; 4], [0.0; 3]);
    };
    let offset = std::array::from_fn(|axis| child_place[axis] - parent_place[axis]);
    (mul(back, child_turn), turn(back, offset))
}

/// From turn `a` to turn `b`, `t` of the way (0 to 1), the short way round.
pub fn blend_rotation(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let side = if (0..4).map(|k| a[k] * b[k]).sum::<f32>() < 0.0 {
        -1.0
    } else {
        1.0
    };
    let mix: [f32; 4] = std::array::from_fn(|k| a[k] * side * (1.0 - t) + b[k] * t);
    let length = mix.iter().map(|part| part * part).sum::<f32>().sqrt();
    if length > SHORTEST_BLEND {
        mix.map(|part| part / length)
    } else {
        b
    }
}

/// From place `a` to place `b`, `t` of the way.
pub fn blend_place(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    /// A quarter turn about the vertical axis.
    const QUARTER: [f32; 4] = [
        0.0,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ];

    fn near(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    #[test]
    fn a_child_is_seen_from_its_parent() {
        // The parent at (1, 0, 0) turned a quarter; the child one metre further along x in the
        // body: from the parent, it is a metre along -y, and turned as the parent is undone.
        let (turned, place) = local((QUARTER, [1.0, 0.0, 0.0]), (QUARTER, [2.0, 0.0, 0.0]));
        assert!(near(&turned, &STILL));
        assert!(near(&place, &[0.0, -1.0, 0.0]));
        // A parent that is no rotation: nothing.
        assert_eq!(
            local(([0.0; 4], [0.0; 3]), (STILL, [1.0; 3])),
            ([0.0; 4], [0.0; 3])
        );
    }

    #[test]
    fn turns_blend_the_short_way_and_stay_units() {
        let half = blend_rotation(STILL, QUARTER, 0.5);
        assert!((half.iter().map(|p| p * p).sum::<f32>() - 1.0).abs() < 1e-5);
        // The opposite sign is the same turn: blending to it moves nothing.
        let opposite = QUARTER.map(|p| -p);
        assert!(near(
            &blend_rotation(QUARTER, opposite, 0.5).map(f32::abs),
            &QUARTER
        ));
        assert!(near(&blend_rotation(STILL, QUARTER, 1.0), &QUARTER));
        assert_eq!(blend_place([0.0; 3], [2.0, 4.0, 6.0], 0.5), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn only_near_units_are_rotations() {
        assert!(unit([0.0, 0.0, 0.0, 1.05]).is_some());
        assert!(unit([0.0; 4]).is_none());
        assert!(!valid_joint(STILL, [f32::NAN, 0.0, 0.0]));
    }
}

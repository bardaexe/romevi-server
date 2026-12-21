// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7f158665:
// `mods/sixm/src/gesture_pose.rs` (`add`, `sub`, `scale`, `dot`, `cross`, `len`, `unit`,
// `rotate`, `axis`, `arc`, `valid`, `smooth`, `solve` and `Axes`), as the combat roll of commit
// dc54648c uses them. Changed by the ROME VI contributors, 2026: turns come from
// `crate::pose::math`; named constants; only what the roll needs.

//! Places, directions and turns in a body's space, and the body's own three directions.

use crate::pose::math::{conj, mul, turn};

/// A place or a direction: `[x, y, z]`, metres.
pub type V = [f32; 3];
/// A turn: `[x, y, z, w]`.
pub type Q = [f32; 4];

/// No turn.
pub const STILL: Q = [0.0, 0.0, 0.0, 1.0];
/// A direction shorter than this has none.
const SHORTEST: f32 = 0.0001;
/// Two directions this close (the cosine between them) are the same: no turn from one to the
/// other.
const SAME_WAY: f32 = 0.99999;
/// A turn whose squared length is within this range is one.
const TURN_RANGE: std::ops::Range<f32> = 0.95..1.05;
/// The least an elbow or a knee stays bent, and the least it folds (metres off its reach).
const KEEP_BENT: f32 = 0.005;

pub fn add(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] + b[k])
}

pub fn sub(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] - b[k])
}

pub fn scale(a: V, by: f32) -> V {
    a.map(|value| value * by)
}

pub fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn len(v: V) -> f32 {
    dot(v, v).sqrt()
}

/// `v` made a metre long; none when it has no direction.
pub fn direction(v: V) -> Option<V> {
    let length = len(v);
    (length.is_finite() && length > SHORTEST).then(|| scale(v, 1.0 / length))
}

/// `v` turned by `q`.
pub fn rotate(q: Q, v: V) -> V {
    turn(q, v)
}

/// A turn of `angle` radians about the direction `about` (a metre long).
pub fn axis(about: V, angle: f32) -> Q {
    let (sin, cos) = (angle * 0.5).sin_cos();
    [about[0] * sin, about[1] * sin, about[2] * sin, cos]
}

/// The shortest turn from direction `a` to direction `b`.
pub fn arc(a: V, b: V) -> Option<Q> {
    let (a, b) = (direction(a)?, direction(b)?);
    let cosine = dot(a, b).clamp(-1.0, 1.0);
    if cosine > SAME_WAY {
        return Some(STILL);
    }
    Some(axis(direction(cross(a, b))?, cosine.acos()))
}

/// Whether `q` is a turn.
pub fn valid(q: Q) -> bool {
    TURN_RANGE.contains(&q.iter().map(|part| part * part).sum::<f32>())
}

/// 0 to 1 with a gentle start and end, for `t` from 0 to 1 (held outside).
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where an elbow and a wrist go (from the shoulder) for a hand at `target`, the elbow bent
/// toward `pole`: two segments `upper` and `lower` long, never stretched straight.
pub fn solve(upper: f32, lower: f32, target: V, pole: V) -> Option<(V, V)> {
    let toward = direction(target)?;
    let reach = len(target).clamp((upper - lower).abs() + KEEP_BENT, upper + lower - KEEP_BENT);
    let along = (upper * upper - lower * lower + reach * reach) / (2.0 * reach);
    let bend = (upper * upper - along * along).max(0.0).sqrt();
    let across = direction(sub(pole, scale(toward, dot(pole, toward))))?;
    Some((
        add(scale(toward, along), scale(across, bend)),
        scale(toward, reach),
    ))
}

/// A bone's turn as its parent sees it, after `change` is made to it in the body's space: the
/// bone is turned `own` and its parent `parent`, both in the body's space.
pub fn local_change(parent: Q, change: Q, own: Q) -> Q {
    mul(conj(parent), mul(change, own))
}

/// A body's own directions in its space: to its right, ahead and up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axes {
    pub right: V,
    pub forward: V,
    pub up: V,
}

impl Axes {
    /// The body's space's own directions.
    pub const LEVEL: Axes = Axes {
        right: [1.0, 0.0, 0.0],
        forward: [0.0, 1.0, 0.0],
        up: [0.0, 0.0, 1.0],
    };

    /// From the head, the spine and a point off to one side of the spine (a shoulder).
    pub fn from_side(head: V, spine: V, side: V) -> Option<Self> {
        let up = direction(sub(head, spine))?;
        let forward = direction(cross(up, sub(side, spine)))?;
        Some(Self {
            up,
            forward,
            right: cross(forward, up),
        })
    }

    /// `v` given in these directions (right, ahead, up), in the body's space.
    pub fn map(&self, v: V) -> V {
        add(
            add(scale(self.right, v[0]), scale(self.forward, v[1])),
            scale(self.up, v[2]),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: V, b: V) -> bool {
        len(sub(a, b)) < 1e-4
    }

    #[test]
    fn an_arc_turns_one_direction_onto_another() {
        let q = arc([1.0, 0.0, 0.0], [0.0, 2.0, 0.0]).unwrap();
        assert!(near(rotate(q, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
        assert_eq!(arc([1.0, 0.0, 0.0], [3.0, 0.0, 0.0]), Some(STILL));
        assert_eq!(arc([0.0; 3], [1.0, 0.0, 0.0]), None);
    }

    #[test]
    fn a_limb_reaches_without_stretching() {
        let (elbow, wrist) = solve(0.3, 0.3, [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]).unwrap();
        assert!((len(elbow) - 0.3).abs() < 1e-4);
        assert!((len(sub(wrist, elbow)) - 0.3).abs() < 1e-4);
        assert!(len(wrist) < 0.6, "never straight");
        assert!(elbow[1] > 0.0, "bent toward the pole");
    }

    #[test]
    fn a_body_s_directions_come_from_its_head_spine_and_side() {
        let axes = Axes::from_side([0.0, 0.0, 1.0], [0.0; 3], [0.2, 0.0, 0.0]).unwrap();
        assert!(near(axes.up, [0.0, 0.0, 1.0]));
        assert!(near(axes.forward, [0.0, 1.0, 0.0]));
        assert!(near(axes.right, [1.0, 0.0, 0.0]));
        assert!(near(axes.map([1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]));
    }
}

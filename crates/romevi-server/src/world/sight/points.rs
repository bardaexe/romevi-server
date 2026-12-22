// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where a viewer may look from and what of a target must be covered. The server knows no
//! model's size, so each kind has a size here; the camera's real place is not on the wire (and
//! would be the game's word), so the points round the eye bound it instead.
use romevi_session::entity::Kind;

use super::{CAMERA_RISE, EYE_HEIGHT, LOOKAHEAD_REACH};

/// A mover whose look-ahead goes farther than this (metres) is also tried halfway.
pub(crate) const LOOKAHEAD_STEP: f32 = 2.0;
/// A viewer in a vehicle has their margin times this: the camera sits farther back.
pub(crate) const VEHICLE_MARGIN: f32 = 2.0;

/// How big something is, from its place (a character's root is about at the hips): how far it
/// reaches sideways, and above its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Size {
    pub(crate) radius: f32,
    pub(crate) above: f32,
}

/// A person, a player or a ped.
pub(crate) const PERSON: Size = Size {
    radius: 0.4,
    above: 0.8,
};
/// A vehicle: half a car's length.
pub(crate) const VEHICLE: Size = Size {
    radius: 2.5,
    above: 1.0,
};
/// An object.
pub(crate) const OBJECT: Size = Size {
    radius: 1.0,
    above: 1.0,
};

/// The size of a shared entity of `kind`.
pub(crate) const fn size(kind: Kind) -> Size {
    match kind {
        Kind::Vehicle => VEHICLE,
        Kind::Ped => PERSON,
        Kind::Object => OBJECT,
    }
}

/// Something in the world as sight takes it: where it is, how it moves (metres a second) and
/// how big it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Body {
    pub(crate) at: [f32; 3],
    pub(crate) velocity: [f32; 3],
    pub(crate) size: Size,
}

/// The viewer: their place and motion, whether they are in a vehicle, and the routing bucket.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Eye {
    pub(crate) at: [f32; 3],
    pub(crate) velocity: [f32; 3],
    pub(crate) in_vehicle: bool,
    pub(crate) bucket: u32,
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scaled(a: [f32; 3], by: f32) -> [f32; 3] {
    a.map(|c| c * by)
}

fn up(by: f32) -> [f32; 3] {
    [0.0, 0.0, by]
}

/// The level unit vectors from `from` towards `to`, and to its left; north and west when they
/// stand one above the other.
fn ahead_and_side(from: [f32; 3], to: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let length = (dx * dx + dy * dy).sqrt();
    if length < f32::EPSILON {
        return ([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]);
    }
    let ahead = [dx / length, dy / length, 0.0];
    (ahead, [-ahead[1], ahead[0], 0.0])
}

impl Eye {
    /// The eye itself: above the viewer's place.
    pub(crate) fn point(&self) -> [f32; 3] {
        add(self.at, up(EYE_HEIGHT))
    }

    /// The margin round this viewer's eye: doubled in a vehicle.
    pub(crate) fn margin(&self, margin: f32) -> f32 {
        if self.in_vehicle {
            margin * VEHICLE_MARGIN
        } else {
            margin
        }
    }

    /// Five points the camera may be at, looking at `target`: the eye, beside it either way,
    /// above it, and above and behind it (the orbit camera).
    pub(crate) fn around(&self, target: [f32; 3], margin: f32) -> [[f32; 3]; 5] {
        let eye = self.point();
        let margin = self.margin(margin);
        let (ahead, side) = ahead_and_side(eye, target);
        let high = add(eye, up(CAMERA_RISE));
        [
            eye,
            add(eye, scaled(side, margin)),
            add(eye, scaled(side, -margin)),
            high,
            add(high, scaled(ahead, -margin)),
        ]
    }
}

impl Body {
    /// Its middle and its top: what the first rays aim at.
    pub(crate) fn middle_and_top(&self) -> [[f32; 3]; 2] {
        [self.at, add(self.at, up(self.size.above))]
    }

    /// Five points round it as seen from `eye`, grown by `margin`: above, either side, and
    /// either side high.
    pub(crate) fn around(&self, eye: [f32; 3], margin: f32) -> [[f32; 3]; 5] {
        let (_, side) = ahead_and_side(eye, self.at);
        let reach = self.size.radius + margin;
        let high = add(self.at, up(self.size.above + margin));
        [
            high,
            add(self.at, scaled(side, reach)),
            add(self.at, scaled(side, -reach)),
            add(high, scaled(side, reach)),
            add(high, scaled(side, -reach)),
        ]
    }
}

/// `at` moved along `velocity` for `seconds`, at most [`LOOKAHEAD_REACH`] away.
pub(crate) fn ahead(at: [f32; 3], velocity: [f32; 3], seconds: f32) -> [f32; 3] {
    let moved = scaled(velocity, seconds);
    let length = moved.iter().map(|c| c * c).sum::<f32>().sqrt();
    if !length.is_finite() || length < f32::EPSILON {
        return at;
    }
    add(at, scaled(moved, length.min(LOOKAHEAD_REACH) / length))
}

/// The straight-line distance between two points.
pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// The point halfway between two.
pub(crate) fn halfway(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (a[i] + b[i]) / 2.0)
}

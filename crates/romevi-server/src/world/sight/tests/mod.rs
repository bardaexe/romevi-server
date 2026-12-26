// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sight's tests: boxes and the scene, then pairs judged on a clock the tests turn.
mod boxes;
mod map;
mod pairs;
mod watch;

use super::points::{Body, Eye, PERSON, VEHICLE};
use super::{Occluder, Occluders, Scene};

/// A wall along the y axis at `x`, from `y0` to `y1`, 10 m high, 0.4 m thick.
pub(super) fn wall(x: f32, (y0, y1): (f32, f32)) -> Occluder {
    Occluder {
        center: [x, (y0 + y1) / 2.0, 0.0],
        size: [0.4, y1 - y0, 20.0],
        heading: 0.0,
        bucket: None,
    }
}

/// A scene of these boxes.
pub(super) fn scene(boxes: &[Occluder]) -> Scene {
    let mut occluders = Occluders::default();
    for (index, occluder) in boxes.iter().enumerate() {
        occluders.name(&format!("box{index}"), *occluder).unwrap();
    }
    Scene::of(&occluders, 1)
}

/// A viewer standing at `at`.
pub(super) fn eye(at: [f32; 3]) -> Eye {
    Eye {
        at,
        velocity: [0.0; 3],
        in_vehicle: false,
        bucket: 0,
    }
}

/// A person standing at `at`.
pub(super) fn person(at: [f32; 3]) -> Body {
    Body {
        at,
        velocity: [0.0; 3],
        size: PERSON,
    }
}

/// A vehicle at `at` moving at `velocity`.
pub(super) fn vehicle(at: [f32; 3], velocity: [f32; 3]) -> Body {
    Body {
        at,
        velocity,
        size: VEHICLE,
    }
}

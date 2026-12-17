// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::Body;

use super::craft::{BLADES_EVERY, Craft, Kept, LET_GO_EVERY};
use super::flight::{
    self, AIR_CLOSE_RATE, AIR_CORRECTION_MOST, AIR_SNAP, AIR_TURN_AT_ONCE, GRAVITY,
};
use super::push::{ROTATION_IN_RADIANS, Seen, Snap};
use super::turn::Turn;

/// A rotation of (pitch, roll, heading) in degrees, as a body carries it.
fn rotation(degrees: [f32; 3]) -> [f32; 3] {
    if ROTATION_IN_RADIANS {
        degrees.map(f32::to_radians)
    } else {
        degrees
    }
}

fn pilot(position: [f32; 3], velocity: [f32; 3], turned: [f32; 3]) -> Body {
    Body {
        velocity,
        rotation: rotation(turned),
        ..Body::at(position, 0.0)
    }
}

fn copy(position: [f32; 3], turned: [f32; 3]) -> Seen {
    Seen {
        position,
        rotation: rotation(turned),
        velocity: [0.0; 3],
    }
}

const FRAME: f32 = 1.0 / 60.0;

#[test]
fn rotations_are_compared_whole() {
    let level = Turn::from_body(rotation([0.0, 0.0, 90.0]));
    assert!(level.degrees_to(level) < 1e-3);
    // 359 and 1 degrees of heading are two apart.
    let a = Turn::from_body(rotation([0.0, 0.0, 359.0]));
    let b = Turn::from_body(rotation([0.0, 0.0, 1.0]));
    assert!((a.degrees_to(b) - 2.0).abs() < 1e-2);
    // A 30 degree bank, whatever the heading.
    let banked = Turn::from_body(rotation([0.0, 30.0, 90.0]));
    assert!((level.degrees_to(banked) - 30.0).abs() < 1e-2);
    // The spin from level to banked turns about the aircraft's own long axis, which is level:
    // the axis is horizontal, and the angle is the bank.
    let (axis, angle) = level.axis_angle_to(banked);
    assert!((angle.to_degrees() - 30.0).abs() < 1e-2);
    assert!(axis[2].abs() < 1e-4, "{axis:?}");
    assert_eq!(level.axis_angle_to(level), ([0.0; 3], 0.0));
}

#[test]
fn a_hovering_copy_holds_itself_up_and_closes_the_gap_on_three_axes() {
    let step = flight::fly(
        &copy([0.0, 0.0, 100.0], [0.0; 3]),
        &pilot([0.0, 0.0, 101.0], [1.0, 0.0, 0.0], [0.0; 3]),
        FRAME,
    );
    assert_eq!((step.snap, step.turn), (None, false));
    let velocity = step.velocity.unwrap();
    assert!((velocity[0] - 1.0).abs() < 1e-5);
    // One metre below: closed at the close rate, and its weight for one frame given back.
    assert!((velocity[2] - (AIR_CLOSE_RATE + GRAVITY * FRAME)).abs() < 1e-4);
    assert_eq!(step.spin, Some([0.0; 3]));
    // Far behind, the push adds at most its limit.
    let far = flight::fly(
        &copy([0.0; 3], [0.0; 3]),
        &pilot([29.0, 0.0, 0.0], [0.0; 3], [0.0; 3]),
        0.0,
    );
    assert!((far.velocity.unwrap()[0] - AIR_CORRECTION_MOST).abs() < 1e-3);
}

#[test]
fn a_copy_far_off_is_put_there_and_one_turned_far_is_turned_at_once() {
    let far = flight::fly(
        &copy([0.0; 3], [0.0; 3]),
        &pilot([AIR_SNAP + 1.0, 0.0, 0.0], [0.0; 3], [0.0; 3]),
        FRAME,
    );
    assert_eq!(far.snap, Some(Snap::Far));
    let turned = flight::fly(
        &copy([0.0; 3], [0.0; 3]),
        &pilot(
            [0.0; 3],
            [30.0, 0.0, 0.0],
            [0.0, AIR_TURN_AT_ONCE * 2.0, 0.0],
        ),
        FRAME,
    );
    assert!(turned.turn);
    // A small bank is spun to, about the long axis (heading 0: the world's y).
    let spun = flight::fly(
        &copy([0.0; 3], [0.0; 3]),
        &pilot([0.0; 3], [0.0, 30.0, 0.0], [0.0, 5.0, 0.0]),
        FRAME,
    );
    let spin = spun.spin.unwrap();
    assert!(!spun.turn && spin[1] > 0.0, "{spin:?}");
    assert!(spin[0].abs() < 1e-4 && spin[2].abs() < 1e-4);
}

#[test]
fn a_landed_copy_on_its_place_is_left_to_the_ground() {
    let still = flight::fly(
        &copy([0.0, 0.0, 30.0], [0.0; 3]),
        &pilot([0.1, 0.0, 30.0], [0.0; 3], [1.0, 0.0, 0.0]),
        FRAME,
    );
    assert_eq!(still, flight::AirStep::default());
}

#[test]
fn a_model_s_craft_and_a_boat_s_anchor() {
    assert_eq!(Craft::of(true, false, false, false), Craft::Air);
    assert_eq!(Craft::of(false, true, false, false), Craft::Air);
    assert_eq!(Craft::of(false, false, true, false), Craft::Boat);
    assert_eq!(Craft::of(false, false, false, true), Craft::Boat);
    assert_eq!(Craft::of(false, false, false, false), Craft::Wheels);
    let start = Instant::now();
    let mut kept = Kept::default();
    assert!(kept.first_anchor());
    assert_eq!(kept.anchor(true, start), Some(true));
    assert!(!kept.first_anchor());
    assert_eq!(kept.anchor(true, start + Duration::from_secs(5)), None);
    // Its driver sets off: let go, and again every half second.
    let off = start + Duration::from_secs(6);
    assert_eq!(kept.anchor(false, off), Some(false));
    assert_eq!(kept.anchor(false, off + LET_GO_EVERY / 2), None);
    assert_eq!(kept.anchor(false, off + LET_GO_EVERY), Some(false));
    assert_eq!(kept.anchor(true, off + LET_GO_EVERY), Some(true));
    // A running aircraft's blades, once a second; stopped, never.
    assert!(kept.blades(true, start));
    assert!(!kept.blades(true, start + BLADES_EVERY / 2));
    assert!(kept.blades(true, start + BLADES_EVERY));
    assert!(!kept.blades(false, start + BLADES_EVERY * 3));
    assert!(kept.blades(true, start + BLADES_EVERY * 3));
}

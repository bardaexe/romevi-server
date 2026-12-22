// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::Body;

use super::push::{self, Seen};
use super::wake::{self, MOVE_OFF_SPEED, SETTLING, WAKE_EVERY, Waking};

/// A copy at rest facing `degrees` (0: north), as the game gives a rotation.
fn asleep(degrees: f32) -> Seen {
    let raw = if push::ROTATION_IN_RADIANS {
        degrees.to_radians()
    } else {
        degrees
    };
    Seen {
        position: [0.0; 3],
        rotation: [0.0, 0.0, raw],
        velocity: [0.0; 3],
    }
}

/// The driver's car going `velocity`.
fn driver(velocity: [f32; 3]) -> Body {
    Body {
        velocity,
        ..Body::at([0.0; 3], 0.0)
    }
}

#[test]
fn a_sleeping_copy_is_pushed_along_its_nose_either_way() {
    let north = asleep(0.0);
    assert_eq!(
        wake::speed(&north, &driver([0.0, 7.0, 0.0]), 0.0),
        Some(7.0)
    );
    assert_eq!(
        wake::speed(&north, &driver([0.0, -3.0, 0.0]), 0.0),
        Some(-3.0)
    );
    assert_eq!(
        wake::speed(&north, &driver([7.0, 0.0, 0.0]), 0.0),
        None,
        "across its nose"
    );
    let west = wake::speed(&asleep(90.0), &driver([-8.0, 0.0, 0.0]), 0.0);
    assert!(west.is_some_and(|along| (along - 8.0).abs() < 1e-3));
}

#[test]
fn it_wakes_as_its_driver_sets_off_not_before() {
    let north = asleep(0.0);
    let setting_off = driver([0.0, MOVE_OFF_SPEED, 0.0]);
    assert_eq!(wake::speed(&north, &setting_off, 0.0), Some(MOVE_OFF_SPEED));
    assert_eq!(wake::speed(&north, &driver([0.0, 0.2, 0.0]), 0.0), None);
}

#[test]
fn an_awake_copy_or_a_slowing_driver_is_left_to_the_push() {
    let mut rolling = asleep(0.0);
    rolling.velocity = [0.0, 0.2, 0.0];
    assert_eq!(wake::speed(&rolling, &driver([0.0, 2.0, 0.0]), 0.0), None);
    assert_eq!(
        wake::speed(&asleep(0.0), &driver([0.0, 2.0, 0.0]), 2.5),
        None,
        "braking"
    );
}

#[test]
fn a_new_copy_settles_first_and_is_woken_at_most_every_half_second() {
    let start = Instant::now();
    let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
    let (north, going) = (asleep(0.0), driver([0.0, 2.0, 0.0]));
    let mut waking = Waking::default();
    assert_eq!(waking.step(&north, &going, start), None, "just made");
    let settled = SETTLING.as_secs_f32();
    assert_eq!(waking.step(&north, &going, at(settled)), Some(2.0));
    let soon = settled + WAKE_EVERY.as_secs_f32() / 2.0;
    assert_eq!(waking.step(&north, &going, at(soon)), None);
    let later = settled + WAKE_EVERY.as_secs_f32();
    assert_eq!(waking.step(&north, &going, at(later)), Some(2.0));
}

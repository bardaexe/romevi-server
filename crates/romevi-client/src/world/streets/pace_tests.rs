// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;

use super::answers::WANDER_SPEED;
use super::pace::{FASTEST_CRUISE, Pace, SLOWED_FOR, cruise_at_handover};

/// A car going `speed` metres a second along the map's x axis.
fn going(speed: f32) -> [f32; 3] {
    [speed, 0.0, 0.0]
}

fn car() -> EntityId {
    EntityId::new(1_048_576).unwrap()
}

#[test]
fn a_parked_or_slow_car_gets_the_ordinary_speed() {
    assert_eq!(cruise_at_handover([0.0; 3]), WANDER_SPEED);
    assert_eq!(cruise_at_handover(going(5.0)), WANDER_SPEED);
}

#[test]
fn a_fast_car_keeps_its_speed() {
    let speed = cruise_at_handover([21.6, 16.2, 0.0]);
    assert!((speed - 27.0).abs() < 0.001, "{speed}");
}

#[test]
fn a_very_fast_car_is_held_to_the_cap() {
    assert_eq!(cruise_at_handover(going(60.0)), FASTEST_CRUISE);
}

#[test]
fn a_speed_that_is_not_a_number_gets_the_ordinary_speed() {
    assert_eq!(cruise_at_handover([f32::NAN, 0.0, 0.0]), WANDER_SPEED);
    assert_eq!(cruise_at_handover(going(f32::INFINITY)), WANDER_SPEED);
}

#[test]
fn a_car_slow_for_five_seconds_is_slowed_once_and_forgotten() {
    let start = Instant::now();
    let mut pace = Pace::default();
    pace.given(car(), 27.0);
    assert!(!pace.slowed(car(), going(27.0), start));
    assert!(!pace.slowed(car(), going(8.0), start + Duration::from_secs(1)));
    let later = start + Duration::from_secs(1) + SLOWED_FOR;
    assert!(!pace.slowed(car(), going(8.0), later - Duration::from_millis(1)));
    assert!(pace.slowed(car(), going(8.0), later));
    assert!(!pace.slowed(car(), going(8.0), later + SLOWED_FOR));
    assert!(pace.is_empty());
}

#[test]
fn a_car_that_dips_for_a_second_keeps_its_speed() {
    let start = Instant::now();
    let mut pace = Pace::default();
    pace.given(car(), 27.0);
    assert!(!pace.slowed(car(), going(8.0), start));
    assert!(!pace.slowed(car(), going(25.0), start + Duration::from_secs(1)));
    assert!(!pace.slowed(car(), going(8.0), start + SLOWED_FOR));
    assert!(!pace.slowed(
        car(),
        going(8.0),
        start + SLOWED_FOR * 2 - Duration::from_millis(1)
    ));
    assert!(!pace.is_empty());
}

#[test]
fn a_car_given_the_ordinary_speed_is_not_watched() {
    let start = Instant::now();
    let mut pace = Pace::default();
    pace.given(car(), WANDER_SPEED);
    assert!(pace.is_empty());
    assert!(!pace.slowed(car(), going(0.0), start + SLOWED_FOR * 2));
}

#[test]
fn a_car_no_longer_driven_is_forgotten() {
    let mut pace = Pace::default();
    pace.given(car(), 27.0);
    pace.keep(&Default::default());
    assert!(pace.is_empty());
}

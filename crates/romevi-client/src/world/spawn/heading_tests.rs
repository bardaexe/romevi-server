// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A teleport with a heading: the order read with it, the body turned once it is placed, at
//! once when near and only as it is set down on a far trip.

use std::time::{Duration, Instant};

use serde_json::json;

use super::orders::{Order, read};
use super::tick::steps;
use super::travel::call;
use super::trip::{CROSS_MIN, RISE, STEADY, Step, Trip, near, release};

const FROM: [f32; 3] = [0.0, 0.0, 10.0];
const TO: [f32; 3] = [2000.0, -1500.0, 40.0];
/// A quarter turn, in radians.
const QUARTER: f32 = std::f32::consts::FRAC_PI_2;

fn teleport(heading: Option<f32>) -> romevi_session::Order {
    romevi_session::Order::Teleport(romevi_session::order::Teleport {
        position: [4.0, 5.0, 6.0],
        heading,
    })
}

#[test]
fn a_teleport_s_heading_is_read_and_one_that_is_no_number_drops_the_order() {
    assert_eq!(
        read(&teleport(Some(QUARTER))),
        Some(Order::Teleport {
            position: [4.0, 5.0, 6.0],
            heading: Some(f64::from(QUARTER)),
        })
    );
    for bad in [f32::NAN, f32::INFINITY] {
        assert_eq!(read(&teleport(Some(bad))), None);
    }
}

#[test]
fn a_near_teleport_places_the_body_then_turns_it() {
    assert_eq!(
        near(TO, Some(QUARTER)),
        [Step::Place(TO), Step::Turn(QUARTER)]
    );
    assert_eq!(near(TO, None), [Step::Place(TO)]);
    let ped = json!("000000000000000000000000000000A1");
    let order = read(&teleport(Some(QUARTER))).unwrap();
    let names: Vec<(&str, _)> = steps(&order, &ped)
        .into_iter()
        .map(|(native, args)| (native.name(), args))
        .collect();
    assert_eq!(names[0].0, "SET_ENTITY_COORDS");
    assert_eq!(
        names[1],
        (
            "SET_ENTITY_HEADING",
            vec![ped.clone(), json!(f64::from(QUARTER))]
        )
    );
    let unturned = read(&teleport(None)).unwrap();
    assert_eq!(steps(&unturned, &ped).len(), 1);
    // The turn is a call the game's own check accepts.
    let (native, args) = call(Step::Turn(QUARTER), &ped);
    assert_eq!(native.name(), "SET_ENTITY_HEADING");
    let native = native.native().unwrap();
    let wire = romevi_natives::prepare(native, &args).unwrap();
    let mut scratch = romevi_natives::Scratch::heap(1 << 16);
    romevi_natives::marshal(native, &wire, &mut scratch).unwrap();
}

#[test]
fn a_far_trip_turns_the_body_as_it_sets_it_down_and_not_before() {
    let mut now = Instant::now();
    let (mut trip, steps) = Trip::start(FROM, TO, Some(QUARTER), now);
    let mut before = steps;
    // Up, then across.
    now += RISE;
    before.extend(trip.step(now, false).0);
    // Held above the target until its ground read as loaded for long enough.
    let frame = Duration::from_millis(100);
    let mut down = Vec::new();
    let frames = (CROSS_MIN + STEADY * 2).as_millis() / frame.as_millis();
    for _ in 0..frames {
        if !down.is_empty() {
            break;
        }
        now += frame;
        let (steps, progress) = trip.step(now, true);
        if progress == super::trip::Progress::Going {
            before.extend(steps);
        } else {
            down = steps;
        }
    }
    assert!(!before.contains(&Step::Turn(QUARTER)), "{before:?}");
    assert_eq!(
        down,
        [Step::Place(TO), Step::Turn(QUARTER), Step::Collision(TO)]
    );
    // Let go as any trip, not turned again.
    now += STEADY * 2;
    trip.step(now, true);
    let (steps, _) = trip.step(now + STEADY, true);
    assert_eq!(steps, release());
}

#[test]
fn a_trip_without_a_heading_and_a_spawn_s_arrival_never_turn_the_body() {
    let now = Instant::now();
    let (trip, _) = Trip::start(FROM, TO, None, now);
    assert_eq!(trip.heading, None);
    let (arrival, steps) = Trip::arrive(TO, now);
    assert_eq!(arrival.heading, None);
    assert!(!steps.iter().any(|step| matches!(step, Step::Turn(_))));
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The places kept clear: their checks, what is in them, the `streets` order without them, and
//! that order's sample for the orders' tests.

use super::clear_zone::*;
use super::*;
use crate::entity::MAP_LIMIT;
use crate::resource::Event;
use serde_json::json;

/// The streets with a place kept clear: the sample's event is its fields.
pub(super) fn sample() -> (Order, Event) {
    let old = |name: &str, args| Event::new(name, args).unwrap();
    (
        Order::Streets(Streets {
            on: true,
            empty: false,
            size: 128.0,
            cells: vec![(-1, 2), (3, 4)],
            peds: 6,
            vehicles: 3,
            clear: vec![ClearZone::Box {
                low: [0.0, 0.0, 0.0],
                high: [5.0, 5.0, 5.0],
            }],
        }),
        old(
            STREETS,
            vec![json!({
                "on": true, "empty": false, "size": 128.0f32,
                "cells": [[-1, 2], [3, 4]], "peds": 6u16, "vehicles": 3u16,
                "clear": [{"shape": "box", "low": [0.0f32, 0.0f32, 0.0f32], "high": [5.0f32, 5.0f32, 5.0f32]}],
            })],
        ),
    )
}

/// A round place 10 m wide round the map's centre, 5 m above the ground.
fn round(floor: Option<f32>, ceiling: Option<f32>) -> ClearZone {
    ClearZone::Round {
        center: [0.0, 0.0, 5.0],
        radius: 10.0,
        floor,
        ceiling,
    }
}

/// A box from `low` to `high`.
fn cube(low: [f32; 3], high: [f32; 3]) -> ClearZone {
    ClearZone::Box { low, high }
}

#[test]
fn a_round_place_is_a_circle_over_the_ground_with_its_edge_inside() {
    let zone = round(None, None);
    assert!(zone.contains([10.0, 0.0, 5.0]));
    assert!(zone.contains([0.0, -10.0, 900.0]));
    assert!(zone.contains([6.0, 8.0, -40.0]));
    assert!(!zone.contains([10.01, 0.0, 5.0]));
    assert!(!zone.contains([7.5, 7.5, 5.0]));
}

#[test]
fn a_floor_and_a_ceiling_limit_a_round_place_with_their_heights_inside() {
    let zone = round(Some(0.0), Some(20.0));
    assert!(zone.contains([0.0, 0.0, 0.0]));
    assert!(zone.contains([0.0, 0.0, 20.0]));
    assert!(!zone.contains([0.0, 0.0, -0.5]));
    assert!(!zone.contains([0.0, 0.0, 20.5]));
    let over_floor = round(Some(0.0), None);
    assert!(over_floor.contains([0.0, 0.0, 5_000.0]));
    assert!(!over_floor.contains([0.0, 0.0, -1.0]));
}

#[test]
fn a_box_holds_its_corners_and_faces() {
    let zone = cube([-5.0, -5.0, 0.0], [5.0, 5.0, 10.0]);
    assert!(zone.contains([-5.0, -5.0, 0.0]));
    assert!(zone.contains([5.0, 5.0, 10.0]));
    assert!(zone.contains([0.0, 5.0, 3.0]));
    assert!(!zone.contains([0.0, 5.1, 3.0]));
    assert!(!zone.contains([0.0, 0.0, 10.1]));
}

#[test]
fn only_places_of_a_size_on_the_map_count() {
    assert!(round(None, None).is_zone());
    assert!(round(Some(1.0), Some(1.0)).is_zone());
    assert!(!round(Some(2.0), Some(1.0)).is_zone());
    assert!(!round(Some(f32::NAN), None).is_zone());
    let sized = |radius| ClearZone::Round {
        center: [0.0; 3],
        radius,
        floor: None,
        ceiling: None,
    };
    assert!(sized(MAX_CLEAR_RADIUS).is_zone());
    assert!(!sized(MAX_CLEAR_RADIUS + 1.0).is_zone());
    assert!(!sized(0.0).is_zone());
    assert!(!sized(f32::INFINITY).is_zone());
    let off_map = ClearZone::Round {
        center: [MAP_LIMIT + 1.0, 0.0, 0.0],
        radius: 1.0,
        floor: None,
        ceiling: None,
    };
    assert!(!off_map.is_zone());
    assert!(cube([0.0; 3], [MAX_CLEAR_SIDE, 1.0, 1.0]).is_zone());
    assert!(!cube([0.0; 3], [MAX_CLEAR_SIDE + 1.0, 1.0, 1.0]).is_zone());
    assert!(!cube([0.0; 3], [1.0, 0.0, 1.0]).is_zone());
    assert!(!cube([0.0, 0.0, 10.0], [1.0, 1.0, 0.0]).is_zone());
    assert!(!cube([f32::NAN, 0.0, 0.0], [1.0; 3]).is_zone());
}

#[test]
fn checked_leaves_out_what_is_no_place_and_keeps_at_most_the_most() {
    let good = round(None, None);
    let bad = round(Some(3.0), Some(1.0));
    assert_eq!(checked(&[bad, good, bad]), vec![good]);
    assert_eq!(
        checked(&vec![good; MAX_CLEAR_ZONES + 5]).len(),
        MAX_CLEAR_ZONES
    );
}

/// The bytes a `streets` order had before it could carry places kept clear.
const OLD_STREETS: &str = r#"{"order":"streets","on":true,"empty":false,"size":128.0,"cells":[[0,0]],"peds":12,"vehicles":8}"#;

#[test]
fn a_streets_order_without_places_reads_and_writes_as_before() {
    let order: Order = serde_json::from_str(OLD_STREETS).unwrap();
    let Order::Streets(streets) = &order else {
        panic!("not streets: {order:?}")
    };
    assert!(streets.clear.is_empty());
    assert_eq!(serde_json::to_string(&order).unwrap(), OLD_STREETS);
}

#[test]
fn places_kept_clear_travel_by_their_shape() {
    let order = Order::Streets(Streets {
        on: false,
        empty: false,
        size: 128.0,
        cells: Vec::new(),
        peds: 0,
        vehicles: 0,
        clear: vec![round(Some(0.0), None), cube([0.0; 3], [1.0; 3])],
    });
    let text = serde_json::to_string(&order).unwrap();
    assert!(text.contains(r#"{"shape":"round","center":[0.0,0.0,5.0],"radius":10.0,"floor":0.0}"#));
    assert!(text.contains(r#"{"shape":"box","low":[0.0,0.0,0.0],"high":[1.0,1.0,1.0]}"#));
    assert_eq!(serde_json::from_str::<Order>(&text).unwrap(), order);
}

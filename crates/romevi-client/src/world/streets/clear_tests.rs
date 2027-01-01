// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The places kept clear: which of a census's pedestrians stand in them, and the order read.

use romevi_game::pools;
use romevi_session::order::{ClearZone, STREETS};
use serde_json::json;

use super::clear::in_zones;
use super::orders::Order;

/// A pedestrian the census found at `position`.
fn found(handle: u32, position: [f32; 3]) -> pools::Found {
    pools::Found {
        address: 0x10_0000 + u64::from(handle) * 0x400,
        handle,
        position,
        population: 2,
    }
}

#[test]
fn only_what_stands_in_a_place_is_kept_out_of_it() {
    let zones = [
        ClearZone::Round {
            center: [0.0; 3],
            radius: 10.0,
            floor: None,
            ceiling: Some(5.0),
        },
        ClearZone::Box {
            low: [100.0, 100.0, 0.0],
            high: [110.0, 110.0, 10.0],
        },
    ];
    let census = vec![
        found(1, [3.0, 4.0, 0.0]),
        found(2, [3.0, 4.0, 6.0]),
        found(3, [50.0, 0.0, 0.0]),
        found(4, [110.0, 100.0, 10.0]),
        found(5, [111.0, 100.0, 5.0]),
    ];
    let kept_out: Vec<u32> = in_zones(census.clone(), &zones)
        .iter()
        .map(|found| found.handle)
        .collect();
    assert_eq!(kept_out, [1, 4]);
    assert!(in_zones(census, &[]).is_empty());
}

#[test]
fn the_places_come_with_the_cells_and_only_places_that_can_be_kept_clear() {
    let order = crate::world::order_from(
        STREETS,
        json!({"on": false, "empty": false, "size": 128.0, "cells": [], "peds": 0, "vehicles": 0,
        "clear": [
            {"shape": "round", "center": [1.0, 2.0, 3.0], "radius": 20.0, "floor": 0.0},
            {"shape": "round", "center": [1.0, 2.0, 3.0], "radius": 0.0},
            {"shape": "box", "low": [0.0, 0.0, 0.0], "high": [5.0, 5.0, 5.0]},
        ]}),
    );
    let Some(Order::Cells { on, clear, .. }) = order.as_ref().and_then(super::orders::read) else {
        panic!("the streets' cells");
    };
    assert!(!on);
    assert_eq!(
        clear,
        [
            ClearZone::Round {
                center: [1.0, 2.0, 3.0],
                radius: 20.0,
                floor: Some(0.0),
                ceiling: None,
            },
            ClearZone::Box {
                low: [0.0; 3],
                high: [5.0; 3],
            },
        ]
    );
}

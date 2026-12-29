// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `vehicleParts`: its sample for `tests`.
use super::*;
use crate::resource::Event;
use crate::vehicle_parts::{PartList, VehicleFitting};
use serde_json::json;

/// New since protocol 42 came out: no event carried it before; the sample's event is its fields.
pub(super) fn sample() -> (Order, Event) {
    let fields = json!({"vehicles": [
        {"entity": 7u32, "revision": 0u32, "fitted": "AQAAAA"},
        {"entity": 8u32, "revision": 2u32, "preset": 9u32, "on": [3u32], "off": [4u32]},
    ]});
    let vehicles = vec![
        VehicleFitting {
            entity: 7,
            fitted: PartList(vec![1]),
            ..VehicleFitting::default()
        },
        VehicleFitting {
            entity: 8,
            revision: 2,
            preset: 9,
            on: vec![3],
            off: vec![4],
            ..VehicleFitting::default()
        },
    ];
    (
        Order::VehicleParts(VehicleParts { vehicles }),
        Event::new(VEHICLE_PARTS, vec![fields]).unwrap(),
    )
}

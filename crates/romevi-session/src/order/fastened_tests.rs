// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `fastened`'s sample for the orders' tests.
use super::*;
use crate::resource::Event;
use serde_json::json;

/// A fastening, new in protocol 36: no event carried it before; the sample's event is its fields.
pub(super) fn sample() -> (Order, Event) {
    let old = |name: &str, args| Event::new(name, args).unwrap();
    (
        Order::Fastened(Fastened {
            all: vec![Fastening {
                subject: 2,
                target: 1_048_576,
                bone: 0x0BAD_CAFE,
                offset: [0.5, -0.25, 1.0],
                rotation: [0.0, 0.0, 90.0],
                collision: false,
            }],
        }),
        old(
            FASTENED,
            vec![json!({
                "all": [{
                    "subject": 2u64,
                    "target": 1_048_576u64,
                    "bone": 0x0BAD_CAFEu32,
                    "offset": [0.5f32, -0.25f32, 1.0f32],
                    "rotation": [0.0f32, 0.0f32, 90.0f32],
                    "collision": false,
                }],
            })],
        ),
    )
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `mapBounds`'s sample for the orders' tests.
use super::*;
use crate::resource::Event;
use serde_json::json;

/// Map bounds, new in protocol 43: no event carried them before; the sample's event is its
/// fields.
pub(super) fn sample() -> (Order, Event) {
    let old = |name: &str, args| Event::new(name, args).unwrap();
    (
        Order::MapBounds(MapBounds {
            boxes: vec![[[29_000.0, -29_500.0, -50.0], [29_800.0, -28_000.0, 600.5]]],
        }),
        old(
            MAP_BOUNDS,
            vec![json!({
                "boxes": [[[29_000.0f32, -29_500.0f32, -50.0f32], [29_800.0f32, -28_000.0f32, 600.5f32]]],
            })],
        ),
    )
}

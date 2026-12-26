// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `fireOut`'s sample for the orders' tests.
use super::*;
use crate::resource::Event;
use serde_json::json;

/// A fire put out, new in protocol 48: no event carried it before; the sample's event is its
/// fields.
pub(super) fn sample() -> (Order, Event) {
    let at = [1.5, -2.25, 30.0];
    (
        Order::FireOut(FireOut { at, radius: 4.5 }),
        Event::new(FIRE_OUT, vec![json!({"at": at, "radius": 4.5f32})]).unwrap(),
    )
}

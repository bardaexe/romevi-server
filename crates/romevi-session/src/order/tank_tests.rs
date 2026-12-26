// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `tank` (protocol 42): its sample for `tests`.
use super::*;
use crate::resource::Event;
use serde_json::json;

/// New in protocol 42: no event carried it before; the sample's event is its fields.
pub(super) fn sample() -> (Order, Event) {
    let fields = json!({"entity": 7u32, "level": 0.25});
    (
        Order::Tank(Tank {
            entity: 7,
            level: 0.25,
        }),
        Event::new(TANK, vec![fields]).unwrap(),
    )
}

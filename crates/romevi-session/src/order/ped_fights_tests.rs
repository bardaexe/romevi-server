// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `pedFights`: its sample for `tests`.
use super::*;
use crate::resource::Event;
use serde_json::json;

/// New since protocol 42 came out: no event carried it before; the sample's event is its fields.
pub(super) fn sample() -> (Order, Event) {
    let fields = json!({"styles": [[7u32, 9u32], [8u32, 0u32]], "falls": [[7u32, 1500u16]]});
    (
        Order::PedFights(PedFights {
            styles: vec![(7, 9), (8, 0)],
            falls: vec![(7, 1500)],
        }),
        Event::new(PED_FIGHTS, vec![fields]).unwrap(),
    )
}

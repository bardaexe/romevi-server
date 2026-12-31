// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order `teleport` with and without a heading (protocol 43), and its sample for `tests`.
use super::*;
use crate::packet::ToClient;
use crate::resource::Event;
use serde_json::json;

/// The order to `position` without a heading, and the event protocol 18 carried it as.
pub(super) fn sample(position: [f32; 3]) -> (Order, Event) {
    let order = Order::Teleport(Teleport {
        position,
        heading: None,
    });
    (order, Event::new(TELEPORT, vec![json!(position)]).unwrap())
}

#[test]
fn a_teleport_says_a_heading_only_when_it_has_one() {
    let plain = ToClient::Order(Order::Teleport(Teleport {
        position: [1.0, 2.0, 3.0],
        heading: None,
    }));
    let bytes = plain.encode().unwrap();
    // Without a heading the bytes are those before protocol 43.
    assert_eq!(
        bytes,
        br#"{"t":"order","order":"teleport","position":[1.0,2.0,3.0]}"#
    );
    assert_eq!(ToClient::decode(&bytes).unwrap(), plain);
    let turned = ToClient::Order(Order::Teleport(Teleport {
        position: [1.0, 2.0, 3.0],
        heading: Some(1.5),
    }));
    let bytes = turned.encode().unwrap();
    assert_eq!(
        bytes,
        br#"{"t":"order","order":"teleport","position":[1.0,2.0,3.0],"heading":1.5}"#
    );
    assert_eq!(ToClient::decode(&bytes).unwrap(), turned);
}

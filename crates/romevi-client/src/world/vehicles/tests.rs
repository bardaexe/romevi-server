// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use serde_json::{Value, json};

use crate::game::making;

use super::copies::{Copy, Vehicles};
use super::orders::Order;
use super::tick::left_behind;
use romevi_session::order::{PROPOSAL, SEAT, SEAT_ORDER};

/// The vehicles' order in `event`, read as the session thread reads it.
fn read(event: &Event) -> Option<Order> {
    romevi_session::Order::from_event(event).and_then(|order| super::orders::read(&order))
}

#[test]
fn the_server_s_answers_and_orders_are_read_and_nothing_else() {
    let event = |name: &str, body: Value| Event::new(name, vec![body]).unwrap();
    assert_eq!(
        read(&event(
            PROPOSAL,
            json!({"reference": 3, "entity": 1048576, "code": 0})
        )),
        Some(Order::Proposal {
            reference: 3,
            entity: EntityId::new(1_048_576),
            code: 0
        })
    );
    assert_eq!(
        read(&event(
            PROPOSAL,
            json!({"reference": 4, "entity": 0, "code": 5})
        )),
        Some(Order::Proposal {
            reference: 4,
            entity: None,
            code: 5
        })
    );
    assert_eq!(
        read(&event(
            SEAT,
            json!({"entity": 1048577, "seat": -1, "granted": false, "code": 2})
        )),
        Some(Order::Seat {
            entity: EntityId::new(1_048_577).unwrap(),
            seat: -1,
            granted: false,
            code: 2
        })
    );
    assert_eq!(
        read(&event(SEAT_ORDER, json!({"entity": 1048577, "seat": null}))),
        Some(Order::Put {
            entity: EntityId::new(1_048_577).unwrap(),
            seat: None
        })
    );
    // A player's id is not a vehicle's, and other events are not orders.
    assert_eq!(
        read(&event(SEAT_ORDER, json!({"entity": 3, "seat": 0}))),
        None
    );
    assert_eq!(read(&event("romevi:damage", json!({}))), None);
}

#[test]
fn a_bucket_change_leaves_the_player_s_cars_in_the_old_bucket() {
    let copy = |adopted| Copy {
        model: 1,
        body: making::Body::Live(0xAB),
        place: [0.0; 3],
        adopted,
        simulating: Some(true),
        generation: 1,
        wrecked: false,
    };
    let then = Instant::now();
    let now = then + Duration::from_secs(60);
    let mut vehicles = Vehicles::default();
    let id = |n: u64| EntityId::new(1_048_576 + n).unwrap();
    vehicles.copies.insert(id(0), copy(true));
    vehicles.copies.insert(id(1), copy(false));
    // Let go of as the change came (its view dropped it first), and long before it.
    vehicles.kept.extend([0x10, 0x20, 0x30]);
    vehicles.released.push_back((0x10, then));
    vehicles
        .released
        .push_back((0x20, then + Duration::from_millis(59_900)));
    let gone = left_behind(&mut vehicles, now);
    assert_eq!(gone, [0x20]);
    assert!(vehicles.copies.values().all(|copy| !copy.adopted));
    assert!(!vehicles.kept.contains(&0x20));
    assert!(vehicles.kept.contains(&0x10) && vehicles.kept.contains(&0x30));
    assert!(vehicles.released.is_empty());
}

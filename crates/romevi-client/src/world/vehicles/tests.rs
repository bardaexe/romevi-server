// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::{Body, Detail, ENTITY_BASE, EntityId, Kind, Shared};
use serde_json::{Value, json};

use crate::game::making;

use super::copies::{Copy, Following, Vehicles};
use super::orders::Order;
use super::tick::{left_behind, vehicles_of};
use romevi_session::order::{PROPOSAL, SEAT, SEAT_ORDER};

/// The vehicles' order in `order`, read as the session thread reads it.
fn read(order: &Option<romevi_session::Order>) -> Option<Order> {
    order.as_ref().and_then(super::orders::read)
}

#[test]
fn the_server_s_answers_and_orders_are_read_and_nothing_else() {
    let event = |name: &str, body: Value| crate::world::order_from(name, body);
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
    assert_eq!(
        read(&event(
            romevi_session::order::REFUSED,
            json!({"target": 2, "code": 1})
        )),
        None
    );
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
        following: Following::default(),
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

/// A shared entity of `kind`, the `n`th.
fn shared(n: u32, kind: Kind) -> Shared {
    Shared {
        id: EntityId::new(u64::from(ENTITY_BASE + n)).unwrap(),
        kind,
        model: u64::from(n),
        body: Body::at([n as f32, 0.0, 0.0], 0.0),
        simulator: None,
        generation: 1,
        seats: Vec::new(),
        street: false,
        detail: Detail::None,
    }
}

/// The vehicles read in place from every shared entity are the list the frame used to filter
/// and clone for them: the same items, in the same order.
#[test]
fn the_vehicles_are_read_in_place_from_every_shared_entity() {
    let entities = [
        shared(1, Kind::Ped),
        shared(2, Kind::Vehicle),
        shared(3, Kind::Object),
        shared(4, Kind::Vehicle),
        shared(5, Kind::Vehicle),
        shared(6, Kind::Ped),
    ];
    // The frame's old list, kept here as the reference.
    let filtered: Vec<Shared> = entities
        .iter()
        .filter(|e| e.kind == Kind::Vehicle)
        .cloned()
        .collect();
    let in_place: Vec<&Shared> = vehicles_of(&entities).collect();
    assert_eq!(in_place, filtered.iter().collect::<Vec<_>>());
    assert_eq!(in_place.len(), 3);
    assert!(vehicles_of(&[shared(7, Kind::Ped)]).next().is_none());
}

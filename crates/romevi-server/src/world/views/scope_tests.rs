// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks a game is told follow what it shows.
use std::collections::BTreeSet;

use romevi_session::entity::{ENTITY_BASE, EntityId};
use romevi_session::order::{Looks, MarksClear, VehicleLooks, WeaponAttachments};
use romevi_session::{Order, PlayerId};

use super::Scope;

const VIEWER: PlayerId = PlayerId::new(1);
/// Vehicle looks in one order, as many as the server puts in one.
const PER_ORDER: usize = 64;

fn vehicle(n: u64) -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE) + n).unwrap()
}

fn players(ids: &[u64]) -> BTreeSet<PlayerId> {
    ids.iter().copied().map(PlayerId::new).collect()
}

fn looks(ids: &[u64]) -> Order {
    Order::Looks(Looks {
        looks: ids.iter().map(|id| (*id, 7, vec![1, 2])).collect(),
        variants: ids.iter().map(|id| (*id, vec![(1, 2)])).collect(),
    })
}

fn told_players(order: Option<Order>) -> Vec<u64> {
    match order {
        Some(Order::Looks(told)) => told.looks.iter().map(|(id, ..)| *id).collect(),
        Some(Order::WeaponAttachments(told)) => told.players.iter().map(|(id, ..)| *id).collect(),
        None => Vec::new(),
        Some(other) => panic!("not a players' order: {other:?}"),
    }
}

fn told_vehicles(orders: Vec<Order>) -> Vec<(u32, u32)> {
    orders
        .into_iter()
        .flat_map(|order| told_vehicle(Some(order)))
        .collect()
}

fn told_vehicle(order: Option<Order>) -> Vec<(u32, u32)> {
    match order {
        Some(Order::VehicleLooks(told)) => told
            .looks
            .iter()
            .map(|(id, preset, _)| (*id, *preset))
            .collect(),
        None => Vec::new(),
        Some(other) => panic!("not a vehicles' order: {other:?}"),
    }
}

#[test]
fn a_game_is_told_only_the_looks_of_the_players_it_shows_and_its_own() {
    let mut scope = Scope::default();
    // Before its first view: only its own.
    assert_eq!(told_players(scope.scoped(VIEWER, looks(&[1, 2, 3]))), [1]);
    scope.shows(VIEWER, players(&[2]), BTreeSet::new());
    assert_eq!(
        told_players(scope.scoped(VIEWER, looks(&[1, 2, 3]))),
        [1, 2]
    );
    assert_eq!(scope.scoped(VIEWER, looks(&[3])), None, "nothing left");
    let attachments = Order::WeaponAttachments(WeaponAttachments {
        players: vec![(2, 5, vec![9]), (3, 5, vec![9])],
    });
    assert_eq!(told_players(scope.scoped(VIEWER, attachments)), [2]);
    assert_eq!(scope.players(VIEWER), players(&[2]));
    // Other orders pass whole.
    let other = Order::MarksClear(MarksClear { resource: None });
    assert_eq!(scope.scoped(VIEWER, other.clone()), Some(other));
    // A stream that opens again starts with nothing given.
    scope.forget(VIEWER);
    assert!(scope.players(VIEWER).is_empty());
}

#[test]
fn a_vehicle_s_look_is_told_when_it_comes_into_view_and_cleared_if_it_went_meanwhile() {
    let mut scope = Scope::default();
    let (car, van) = (vehicle(1), vehicle(2));
    let look = |id: EntityId| (id == car).then(|| (3, vec![4, 5]));
    let entered = scope.shows(VIEWER, BTreeSet::new(), [car, van].into());
    assert_eq!(entered.entities, [car, van]);
    let told = scope.entered_looks(VIEWER, &entered, (look, PER_ORDER));
    assert_eq!(told_vehicles(told), [(car.get(), 3)]);
    // Seen still: nothing entered.
    let entered = scope.shows(VIEWER, BTreeSet::new(), [car, van].into());
    assert!(entered.entities.is_empty());
    // A change is told while it is shown, not once it left.
    let change = || {
        Order::VehicleLooks(VehicleLooks {
            looks: vec![(van.get(), 6, Vec::new())],
        })
    };
    assert_eq!(
        told_vehicle(scope.scoped(VIEWER, change())),
        [(van.get(), 6)]
    );
    scope.shows(VIEWER, BTreeSet::new(), BTreeSet::new());
    assert_eq!(scope.scoped(VIEWER, change()), None);
    // Back in view: the car's look again; the van's was cleared meanwhile, so the game, which
    // keeps it, is told it has none.
    let entered = scope.shows(VIEWER, BTreeSet::new(), [car, van].into());
    let told = scope.entered_looks(VIEWER, &entered, (look, PER_ORDER));
    assert_eq!(told_vehicles(told), [(car.get(), 3), (van.get(), 0)]);
    // Told that, it is not told again.
    scope.shows(VIEWER, BTreeSet::new(), BTreeSet::new());
    let entered = scope.shows(VIEWER, BTreeSet::new(), [van].into());
    assert_eq!(
        told_vehicles(scope.entered_looks(VIEWER, &entered, (look, PER_ORDER))),
        []
    );
}

#[test]
fn many_vehicles_coming_into_view_are_told_in_orders_that_fit_a_packet() {
    let mut scope = Scope::default();
    let full: Vec<u32> = (1..=romevi_session::vehicle_look::MAX_VEHICLE_LOOK_PARTS as u32)
        .map(|part| part | 0x8000_0000)
        .collect();
    let all: BTreeSet<EntityId> = (0..(PER_ORDER as u64 * 2 + 1)).map(vehicle).collect();
    let entered = scope.shows(VIEWER, BTreeSet::new(), all);
    let look = |_| Some((u32::MAX, full.clone()));
    let orders = scope.entered_looks(VIEWER, &entered, (look, PER_ORDER));
    assert_eq!(orders.len(), 3);
    for order in orders {
        let bytes = romevi_session::packet::ToClient::Order(order)
            .encode()
            .unwrap();
        assert!(bytes.len() <= romevi_session::packet::MAX_PACKET);
    }
}

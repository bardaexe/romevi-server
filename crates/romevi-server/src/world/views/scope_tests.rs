// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The looks a game is told follow what it shows.
use std::collections::BTreeSet;

use romevi_session::entity::{ENTITY_BASE, EntityId};
use romevi_session::order::{
    Carries, Fastened, Fastening, Looks, MarksClear, Sits, Spared, VehicleLooks, WeaponAttachments,
};
use romevi_session::sit::Sit;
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
        heights: ids.iter().map(|id| (*id, 187)).collect(),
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

const BENCH: Sit = Sit {
    scenario: 7,
    at: [10.0, 0.0, 0.0],
    heading: 90.0,
};

fn sits(players: &[(u64, Option<Sit>)]) -> Order {
    Order::Sits(Sits {
        players: players.to_vec(),
    })
}

#[test]
fn a_sit_is_told_only_to_games_that_show_the_player_and_when_they_come_into_view() {
    let mut scope = Scope::default();
    scope.shows(VIEWER, players(&[2]), BTreeSet::new());
    // Of two players who sit down, the one the game shows (and its own player's sit).
    let told = scope.scoped(
        VIEWER,
        sits(&[(1, Some(BENCH)), (2, Some(BENCH)), (3, Some(BENCH))]),
    );
    assert_eq!(told, Some(sits(&[(1, Some(BENCH)), (2, Some(BENCH))])));
    // The hidden one, once they come into view.
    let entered = scope.shows(VIEWER, players(&[3]), BTreeSet::new());
    let told = scope.entered_sits(VIEWER, &entered, (|_| Some(BENCH), PER_ORDER));
    assert_eq!(told, [sits(&[(3, Some(BENCH))])]);
    // Player 2 stood up out of view: said when they are back, once.
    assert_eq!(scope.scoped(VIEWER, sits(&[(2, None)])), None);
    let entered = scope.shows(VIEWER, players(&[2, 3]), BTreeSet::new());
    let told = scope.entered_sits(VIEWER, &entered, (|_| None, PER_ORDER));
    assert_eq!(told, [sits(&[(2, None)])]);
    scope.shows(VIEWER, players(&[3]), BTreeSet::new());
    let entered = scope.shows(VIEWER, players(&[2, 3]), BTreeSet::new());
    let told = scope.entered_sits(VIEWER, &entered, (|_| None, PER_ORDER));
    assert!(told.is_empty());
}

#[test]
fn a_carry_is_told_while_the_game_shows_both_players() {
    let carries = |pairs: &[(u64, u64)]| {
        Order::Carries(Carries {
            pairs: pairs.to_vec(),
        })
    };
    let all = [(1, 2), (3, 4)];
    let mut scope = Scope::default();
    assert_eq!(
        scope.scoped(VIEWER, carries(&all)),
        None,
        "before its first view"
    );
    scope.shows(VIEWER, players(&[2, 3]), BTreeSet::new());
    // The game's own player carries 2; of the other pair only the carrier is shown.
    assert_eq!(
        scope.scoped(VIEWER, carries(&all)),
        Some(carries(&[(1, 2)]))
    );
    assert_eq!(scope.carries(VIEWER, &all), None, "told already");
    let entered = scope.shows(VIEWER, players(&[2, 3, 4]), BTreeSet::new());
    assert_eq!(entered.players, [PlayerId::new(4)]);
    assert_eq!(scope.carries(VIEWER, &all), Some(carries(&all)));
    // Out of view again: the pair is let go of.
    let left = scope.shows(VIEWER, players(&[2, 3]), BTreeSet::new());
    assert!(left.players_left && !left.is_empty());
    assert_eq!(scope.carries(VIEWER, &all), Some(carries(&[(1, 2)])));
}

#[test]
fn whom_a_player_cannot_hurt_is_told_of_those_their_game_shows_alone() {
    let ped = vehicle(4).get();
    let all = || vec![2, 3, u64::from(ped)];
    let told = |targets: &[u64]| {
        Some(Order::Spared(Spared {
            targets: targets.to_vec(),
        }))
    };
    let mut scope = Scope::default();
    assert_eq!(scope.spared(VIEWER, all()), None, "before its first view");
    scope.shows(VIEWER, players(&[2]), BTreeSet::new());
    assert_eq!(scope.spared(VIEWER, all()), told(&[2]));
    assert_eq!(scope.spared(VIEWER, all()), None, "told already");
    scope.shows(VIEWER, players(&[2]), BTreeSet::from([vehicle(4)]));
    assert_eq!(scope.spared(VIEWER, all()), told(&[2, u64::from(ped)]));
    assert_eq!(scope.spared(VIEWER, Vec::new()), told(&[]));
    assert_eq!(scope.spared(VIEWER, all()), told(&[2, u64::from(ped)]));
    // The push stream opens again, and the protection ended meanwhile: the game, which keeps the
    // list it had, is told that it is nobody now. Once.
    scope.forget(VIEWER);
    scope.shows(VIEWER, players(&[2]), BTreeSet::new());
    assert_eq!(scope.spared(VIEWER, Vec::new()), told(&[]));
    assert_eq!(scope.spared(VIEWER, Vec::new()), None);
}

#[test]
fn nothing_is_to_tell_of_a_view_until_a_look_a_sit_or_a_carry_was_decided() {
    let mut scope = Scope::default();
    let entered = scope.shows(VIEWER, players(&[2]), BTreeSet::new());
    assert!(!scope.may_tell(&entered));
    scope.note(&looks(&[2]));
    assert!(!scope.may_tell(&entered), "players' looks come another way");
    // A sit decided while 2 was not shown: the view that shows them has something to tell.
    scope.note(&sits(&[(2, Some(BENCH))]));
    assert!(scope.may_tell(&entered));
    let same = scope.shows(VIEWER, players(&[2]), BTreeSet::new());
    assert!(!scope.may_tell(&same), "nothing came or went");
}

#[test]
fn a_fastening_is_told_while_the_game_shows_the_player_and_what_holds_them() {
    let car = u64::from(romevi_session::entity::ENTITY_BASE);
    let fastening = |subject, target| Fastening {
        subject,
        target,
        bone: 0,
        offset: [0.0; 3],
        rotation: [0.0; 3],
        collision: false,
    };
    let told = |all: &[Fastening]| Some(Order::Fastened(Fastened { all: all.to_vec() }));
    let all = [fastening(1, 2), fastening(3, 4), fastening(5, car)];
    let mut scope = Scope::default();
    assert_eq!(scope.fastened(VIEWER, &all), None, "before its first view");
    scope.shows(VIEWER, players(&[2, 3, 5]), BTreeSet::new());
    // The game's own player hangs on 2; 4 and the car are hidden, and named to nobody.
    let order = told(&all).unwrap();
    scope.note(&order);
    assert_eq!(scope.scoped(VIEWER, order), told(&all[..1]));
    assert_eq!(scope.fastened(VIEWER, &all), None, "told already");
    let entities = BTreeSet::from([EntityId::new(car).unwrap()]);
    let entered = scope.shows(VIEWER, players(&[2, 3, 5]), entities);
    assert!(scope.may_tell(&entered));
    assert_eq!(scope.fastened(VIEWER, &all), told(&[all[0], all[2]]));
    // Let go: the list without it.
    assert_eq!(scope.fastened(VIEWER, &all[1..2]), told(&[]));
}

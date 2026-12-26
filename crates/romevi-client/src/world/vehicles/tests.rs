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
            seat: None,
            jump: false
        })
    );
    assert_eq!(
        read(&event(
            SEAT_ORDER,
            json!({"entity": 1048577, "seat": null, "jump": true})
        )),
        Some(Order::Put {
            entity: EntityId::new(1_048_577).unwrap(),
            seat: None,
            jump: true
        })
    );
    assert_eq!(super::orders::leave_flags(true), 16);
    assert_eq!(super::orders::leave_flags(false), 0);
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
        taken_over: false,
        generation: 1,
        wrecked: false,
        held: Default::default(),
        doors: Default::default(),
        following: Following::default(),
        scripted: false,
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
        take: romevi_session::entity::Take::ALL,
        seats: Vec::new(),
        street: false,
        event: false,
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

#[test]
fn a_copy_plays_the_server_s_station_and_the_driver_s_tuning_is_said_once() {
    use super::radio::{REPORT_AGAIN, SETTLE, Step, Tuning};
    use romevi_session::radio::{OFF, SERVER, UNKNOWN};
    const ROCK: u32 = 0x1111_1111;
    const TALK: u32 = 0x2222_2222;
    let start = Instant::now();
    let at = |seconds: u64| start + Duration::from_secs(seconds);

    // Someone else's car: nothing known leaves it be; a station is tuned once.
    let mut passenger = Tuning::default();
    assert_eq!(passenger.step(UNKNOWN, None, at(0)), Step::Keep);
    assert_eq!(passenger.step(ROCK, None, at(0)), Step::Tune(ROCK));
    assert_eq!(passenger.step(ROCK, None, at(1)), Step::Keep);
    assert_eq!(passenger.step(SERVER, None, at(2)), Step::Tune(SERVER));

    // At the wheel of a car nothing was decided of: what the game plays is said, once.
    let mut driver = Tuning::default();
    assert_eq!(driver.step(UNKNOWN, Some(ROCK), at(0)), Step::Report(ROCK));
    assert_eq!(driver.step(UNKNOWN, Some(ROCK), at(1)), Step::Keep);
    // Not in the views yet after a while: said again.
    assert_eq!(
        driver.step(UNKNOWN, Some(ROCK), at(0) + REPORT_AGAIN),
        Step::Report(ROCK)
    );
    // The views carry it: nothing to tune, nothing to say.
    assert_eq!(driver.step(ROCK, Some(ROCK), at(5)), Step::Keep);
    // The player tunes another station, then the radio off: each said.
    assert_eq!(driver.step(ROCK, Some(TALK), at(6)), Step::Report(TALK));
    assert_eq!(driver.step(TALK, Some(TALK), at(7)), Step::Keep);
    assert_eq!(driver.step(TALK, Some(OFF), at(8)), Step::Report(OFF));
    assert_eq!(driver.step(OFF, Some(OFF), at(9)), Step::Keep);

    // A resource tunes it to the server's station: the game's radio goes off, which is not said.
    assert_eq!(driver.step(SERVER, Some(OFF), at(10)), Step::Tune(SERVER));
    assert_eq!(driver.step(SERVER, Some(ROCK), at(10)), Step::Keep);
    assert_eq!(driver.step(SERVER, Some(OFF), at(10) + SETTLE), Step::Keep);
    // The player picks a station of the game's: the server's station is left.
    assert_eq!(
        driver.step(SERVER, Some(ROCK), at(10) + SETTLE),
        Step::Report(ROCK)
    );
    assert_eq!(driver.step(ROCK, Some(ROCK), at(13)), Step::Keep);
    // The same resource word again later is tuned again.
    assert_eq!(driver.step(SERVER, Some(ROCK), at(14)), Step::Tune(SERVER));
    // Nothing the game says that is not a station of its own is said.
    let mut silent = Tuning::default();
    assert_eq!(silent.step(UNKNOWN, Some(SERVER), at(0)), Step::Keep);
}

/// Player `n`'s id, or a ped's (an entity id, from `ENTITY_BASE`) as seats hold it.
fn holder(n: u64) -> romevi_session::PlayerId {
    romevi_session::PlayerId::new(n)
}

/// The game's enter is turned to a passenger seat only at a seat another player holds: not at
/// a free seat, not at the player's own, not at a ped's.
#[test]
fn only_a_seat_another_player_holds_is_turned_to_a_passenger_seat() {
    use super::board::held_by_other_player;
    use romevi_session::DRIVER;
    let me = holder(1);
    let ped = holder(u64::from(ENTITY_BASE) + 7);
    let seats = [(DRIVER, holder(2)), (0, ped), (1, me)];
    assert!(held_by_other_player(&seats, DRIVER, me));
    assert!(!held_by_other_player(&seats, 0, me), "a ped's seat");
    assert!(!held_by_other_player(&seats, 1, me), "the player's own");
    assert!(!held_by_other_player(&seats, 2, me), "a free seat");
}

/// The passenger seat asked for instead is the first nobody holds, never the driver's, and
/// none in a full car.
#[test]
fn the_passenger_seat_asked_for_is_the_first_free_one() {
    use super::board::free_passenger_seat;
    use romevi_session::DRIVER;
    let seats = [(DRIVER, holder(2)), (0, holder(3))];
    assert_eq!(free_passenger_seat(&seats, 3), Some(1));
    assert_eq!(free_passenger_seat(&[(DRIVER, holder(2))], 1), Some(0));
    assert_eq!(free_passenger_seat(&seats, 1), None, "full");
    assert_eq!(free_passenger_seat(&seats, 0), None, "no passenger seats");
    assert_eq!(free_passenger_seat(&[], -1), None);
}

/// A resource makes a car and puts the player in it at once: the order comes before the car.
#[test]
fn a_seat_in_a_car_not_made_yet_waits_for_it() {
    use super::board::{PLACE_WITHIN, place_due};
    use romevi_session::DRIVER;
    const CAR: u128 = 77;
    let start = Instant::now();
    let car = EntityId::new(u64::from(ENTITY_BASE) + 1).unwrap();
    let mut placing = Some((car, DRIVER, start));
    let soon = start + Duration::from_millis(200);
    assert_eq!(place_due(&mut placing, |_| None, start), None);
    assert!(placing.is_some(), "still waiting");
    let there = |id| (id == car).then_some(CAR);
    let due = place_due(&mut placing, there, soon);
    assert_eq!(due, Some((car, CAR, DRIVER)));
    assert_eq!(place_due(&mut placing, there, soon), None, "once");
    // A car that never comes is given up.
    placing = Some((car, DRIVER, start));
    assert_eq!(
        place_due(&mut placing, |_| None, start + PLACE_WITHIN),
        None
    );
    assert!(placing.is_none());
}

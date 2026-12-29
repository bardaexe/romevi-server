// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own Repair at a gas station on a server without resources: the game's price is
//! booked from the game's money as any other spend, and the repair counts only while the owner's
//! switches let it.
use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind};
use romevi_session::{Motion, Transform};

use super::game_tests::{balances, with_player};
use crate::app::{Hub, Requester};
use crate::world::entities::Origin;
use crate::world::money::Balances;
use crate::world::vehicles::stations::A_STATION;

/// A model no game would make.
const MODEL: u64 = 0x0123_4567_89AB_CDEF;
/// What the game's own Repair took from the player's cash, as the game reports it.
const PRICE: i64 = 40;

fn set(shared: &Hub, name: &str, value: &str) {
    let mut convars = shared.convars.write().unwrap();
    convars.insert(name.into(), value.into());
}

/// A car at a station, simulated by `asking`'s game, with its player beside it.
fn car_at_a_station(shared: &Hub, asking: &Requester) -> EntityId {
    shared.world(|world| {
        let at = Body::at(A_STATION, 0.0);
        let origin = Origin::Resource("test".into());
        let car = world.entities.create(Kind::Vehicle, MODEL, &at, origin);
        let car = car.unwrap();
        world.entities.hand(car, Some(asking.id));
        world.players.get_mut(&asking.id).unwrap().motion = Some(Motion {
            sequence: 1,
            transform: Some(Transform::new(A_STATION, 0.0).unwrap()),
        });
        car
    })
}

fn repairs(shared: &Hub, car: EntityId) -> u8 {
    shared.world(|world| world.vehicle_state(car).unwrap().condition.repairs)
}

#[test]
fn a_station_s_repair_is_paid_from_the_game_s_money_and_counts_while_it_is_on() {
    let (server, asking, _pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    let car = car_at_a_station(shared, &asking);
    shared.game_money(&asking, 100, 0);
    // Gas stations are off by default: no repair there counts.
    shared.repaired(&asking, car.get());
    assert_eq!(repairs(shared, car), 0);
    set(shared, "gas_stations", "on");
    shared.repaired(&asking, car.get());
    assert_eq!(repairs(shared, car), 1, "the service is on by default");
    // The game's own price, as it reports its money: a spend, booked and kept.
    shared.game_money(&asking, -PRICE, 0);
    let left = Balances {
        cash: 100 - PRICE,
        bank: 0,
    };
    assert_eq!(balances(shared, "acc1"), left);
    // `set vehicle_repair_service off`: a later repair does not count.
    set(shared, "vehicle_repair_service", "off");
    let later = Instant::now();
    shared.world(|world| {
        let vehicle = world.entities.get_mut(car).unwrap();
        vehicle.tank.repaired = later.checked_sub(std::time::Duration::from_secs(60));
    });
    shared.repaired(&asking, car.get());
    assert_eq!(repairs(shared, car), 1);
    set(shared, "vehicle_repair_service", "on");
    shared.repaired(&asking, car.get());
    assert_eq!(repairs(shared, car), 2);
}

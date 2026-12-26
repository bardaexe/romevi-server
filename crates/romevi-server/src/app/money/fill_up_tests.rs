// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A fill-up at a gas station and the player's money, on a server without resources.
use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind};
use romevi_session::order::Tank;
use romevi_session::packet::ToClient;
use romevi_session::{Motion, Order, Transform};

use super::game_tests::{balances, with_player};
use crate::app::{Hub, Requester};
use crate::resources::Outgoing;
use crate::resources::push_queue::PushReceiver;
use crate::world::entities::Origin;
use crate::world::money::{Balances, Cause};
use crate::world::vehicles::stations::A_STATION;

/// A model no game would make.
const MODEL: u64 = 0x0123_4567_89AB_CDEF;

fn set(shared: &Hub, name: &str, value: &str) {
    let mut convars = shared.convars.write().unwrap();
    convars.insert(name.into(), value.into());
}

/// An empty car at a pump, simulated by `asking`'s game, with its player beside it.
fn empty_car(shared: &Hub, asking: &Requester) -> EntityId {
    shared.world(|world| {
        let at = Body::at(A_STATION, 0.0);
        let origin = Origin::Resource("test".into());
        let car = world.entities.create(Kind::Vehicle, MODEL, &at, origin);
        let car = car.unwrap();
        world.entities.hand(car, Some(asking.id));
        world.set_fuel(car, 0.0, Instant::now()).unwrap();
        world.players.get_mut(&asking.id).unwrap().motion = Some(Motion {
            sequence: 1,
            transform: Some(Transform::new(A_STATION, 0.0).unwrap()),
        });
        car
    })
}

fn fuel(shared: &Hub, car: EntityId) -> Option<u8> {
    shared.world(|world| world.vehicle_state(car).unwrap().fuel)
}

/// The levels each `tank` order on the stream so far put back.
fn put_back(pushed: &PushReceiver) -> Vec<f32> {
    pushed
        .try_iter()
        .filter_map(|outgoing| match outgoing {
            Outgoing::Packets(bytes) => match ToClient::decode(&bytes).ok()? {
                ToClient::Order(Order::Tank(Tank { level, .. })) => Some(level),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

#[test]
fn a_fill_up_is_paid_at_the_server_s_price_or_taken_back() {
    let (server, asking, pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    let car = empty_car(shared, &asking);
    set(shared, "gas_stations", "on");
    set(shared, "fuel_price", "2");
    // A full tank is 50 litres: 100 dollars.
    shared.game_money(&asking, 99, 0);
    shared.filled_up(&asking, (car.get(), 1.0));
    assert_eq!(fuel(shared, car), Some(0), "not enough money");
    assert_eq!(put_back(&pushed), [0.0]);
    assert_eq!(balances(shared, "acc1"), Balances { cash: 99, bank: 0 });
    shared.game_money(&asking, 0, 30);
    let _ = shared.money().take_changed();
    shared.filled_up(&asking, (car.get(), 1.0));
    assert_eq!(fuel(shared, car), Some(200));
    assert!(put_back(&pushed).is_empty());
    assert_eq!(balances(shared, "acc1"), Balances { cash: 0, bank: 29 });
    let changed = shared.money().take_changed();
    assert!(
        changed
            .iter()
            .all(|changed| changed.cause == Cause::Purchase)
    );
    assert_eq!(changed.len(), 2, "cash and bank");
}

#[test]
fn with_gas_stations_off_nothing_is_filled_or_paid() {
    let (server, asking, pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    let car = empty_car(shared, &asking);
    shared.game_money(&asking, 500, 0);
    // Off is what a server has until its owner turns it on.
    shared.filled_up(&asking, (car.get(), 1.0));
    assert_eq!(fuel(shared, car), Some(0));
    assert_eq!(put_back(&pushed), [0.0]);
    let kept = Balances { cash: 500, bank: 0 };
    assert_eq!(balances(shared, "acc1"), kept);
}

#[test]
fn it_is_free_where_there_is_no_balance_to_take_from() {
    for (account, enabled) in [(None, "on"), (Some("acc1"), "off")] {
        let (server, asking, _pushed) = with_player(account);
        let shared = &server.shared;
        let car = empty_car(shared, &asking);
        set(shared, "gas_stations", "on");
        set(shared, "money_enabled", enabled);
        shared.filled_up(&asking, (car.get(), 1.0));
        assert_eq!(fuel(shared, car), Some(200), "{account:?}");
    }
}

#[test]
fn a_price_whose_vehicle_is_gone_is_not_taken() {
    let (server, asking, _pushed) = with_player(Some("acc1"));
    let shared = &server.shared;
    shared.game_money(&asking, 500, 0);
    let fill = crate::world::money::FillUp {
        vehicle: (1 << 20) + 9,
        from: 0,
        to: 200,
        cost: 50,
        asked: Instant::now(),
    };
    shared.money_proposed(crate::world::money::Proposal {
        player: asking.id.get(),
        account: "acc1".into(),
        change: fill.payment().unwrap(),
        cause: Cause::Purchase,
        event: None,
        fill_up: Some(fill),
    });
    let kept = Balances { cash: 500, bank: 0 };
    assert_eq!(balances(shared, "acc1"), kept);
}

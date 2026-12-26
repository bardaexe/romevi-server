// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A reported fill-up, the world's rules alone.
use std::time::Instant;

use romevi_session::entity::EntityId;
use romevi_session::order::Tank;
use romevi_session::{Order, PlayerId, Transform};
use serde_json::json;

use crate::world::World;
use crate::world::money::FillUp;
use crate::world::vehicles::stations::A_STATION;

use super::fill_up::{Judged, Pumps, SETTLED_WITHIN};
use super::state_tests::{car, member, world};

/// The player whose game simulates the tests' car, and another.
const DRIVER_ID: u64 = 1;
const OTHER_ID: u64 = 2;
/// A quarter of a tank, as the server has it.
const QUARTER: u8 = 50;

const OPEN: Pumps = Pumps {
    open: true,
    price: 2.0,
};

fn stand(world: &mut World<()>, player: u64, position: [f32; 3]) {
    let player = world.players.get_mut(&PlayerId::new(player)).unwrap();
    player.motion.as_mut().unwrap().transform = Some(Transform::new(position, 0.0).unwrap());
}

/// The driver's car at a pump with a quarter of a tank, the driver beside it.
fn at_the_pump(now: Instant) -> (World<()>, EntityId) {
    let mut world = world(now);
    let id = car(&mut world);
    let moved = world
        .entities
        .decide_body(id, |body| body.position = A_STATION);
    moved.unwrap();
    stand(&mut world, DRIVER_ID, A_STATION);
    world.set_fuel(id, 0.25, now).unwrap();
    (world, id)
}

/// What `player`'s game gets for a report of a full tank.
fn full(world: &mut World<()>, player: u64, id: EntityId, pumps: Pumps, now: Instant) -> Judged {
    world.judge_fill(&member(player), (id.get(), 1.0), pumps, now)
}

fn to_pay(judged: Judged) -> FillUp {
    match judged {
        Judged::ToPay(fill) => fill,
        Judged::Ignored => panic!("ignored"),
        Judged::Refused(_) => panic!("refused"),
    }
}

/// Whether it was refused, with the server's level put back in the driver's game.
fn refused(judged: Judged) -> bool {
    let Judged::Refused(decisions) = judged else {
        return false;
    };
    let [(to, Order::Tank(Tank { level, .. }))] = decisions.orders.as_slice() else {
        panic!("one order to the driver: {:?}", decisions.orders);
    };
    assert_eq!((*to, *level), (PlayerId::new(DRIVER_ID), 0.25));
    true
}

#[test]
fn the_price_is_for_the_rise_from_the_server_s_level() {
    let now = Instant::now();
    let (mut world, id) = at_the_pump(now);
    // 50 litres, three quarters of them, at 2 dollars.
    let fill = to_pay(full(&mut world, DRIVER_ID, id, OPEN, now));
    assert_eq!((fill.from, fill.to, fill.cost), (QUARTER, 200, 75));
    assert_eq!(world.fuel(id), Some(QUARTER), "nothing before it is paid");
    // Another report meanwhile is not judged, and not paid twice.
    let again = full(&mut world, DRIVER_ID, id, OPEN, now);
    assert!(matches!(again, Judged::Ignored));
    let told = world.settle_fill(PlayerId::new(DRIVER_ID), &fill, true, now);
    assert_eq!(world.fuel(id), Some(200));
    assert!(told.orders.is_empty());
    let [(source, heard)] = told.resources.as_slice() else {
        panic!("one event");
    };
    assert_eq!(
        (*source, heard.name.as_str()),
        (DRIVER_ID, "romevi:vehicleFilledUp")
    );
    let body = json!({
        "vehicle": id.get(),
        "fillUp": {"from": 0.25, "to": 1.0, "cost": 75},
    });
    assert_eq!(heard.args, [body]);
}

#[test]
fn an_unpaid_one_leaves_the_tank_as_it_was() {
    let now = Instant::now();
    let (mut world, id) = at_the_pump(now);
    let fill = to_pay(full(&mut world, DRIVER_ID, id, OPEN, now));
    let told = world.settle_fill(PlayerId::new(DRIVER_ID), &fill, false, now);
    assert!(told.resources.is_empty());
    assert!(refused(Judged::Refused(Box::new(told))));
    assert_eq!(world.fuel(id), Some(QUARTER));
    // It may be tried again, and one nobody settled is given up.
    to_pay(full(&mut world, DRIVER_ID, id, OPEN, now));
    let newer = to_pay(full(&mut world, DRIVER_ID, id, OPEN, now + SETTLED_WITHIN));
    assert!(!world.fill_waits(&fill));
    assert!(world.fill_waits(&newer));
}

#[test]
fn it_counts_only_at_a_station_standing_still_with_its_player() {
    let now = Instant::now();
    let far = A_STATION.map(|along| along + 100.0);
    let judge = |change: &dyn Fn(&mut World<()>, EntityId)| {
        let (mut world, id) = at_the_pump(now);
        change(&mut world, id);
        full(&mut world, DRIVER_ID, id, OPEN, now)
    };
    to_pay(judge(&|_, _| {}));
    assert!(refused(judge(&|world, id| {
        let moved = world.entities.decide_body(id, |body| body.position = far);
        moved.unwrap();
        stand(world, DRIVER_ID, far);
    })));
    assert!(refused(judge(&|world, id| {
        let moved = world
            .entities
            .decide_body(id, |body| body.velocity = [10.0, 0.0, 0.0]);
        moved.unwrap();
    })));
    assert!(refused(judge(&|world, _| stand(world, DRIVER_ID, far))));
}

#[test]
fn a_closed_pump_a_level_that_did_not_rise_and_another_s_car_sell_nothing() {
    let now = Instant::now();
    let (mut world, id) = at_the_pump(now);
    let closed = Pumps {
        open: false,
        ..OPEN
    };
    assert!(refused(full(&mut world, DRIVER_ID, id, closed, now)));
    let same = world.judge_fill(&member(DRIVER_ID), (id.get(), 0.25), OPEN, now);
    assert!(refused(same));
    let others = full(&mut world, OTHER_ID, id, OPEN, now);
    assert!(matches!(others, Judged::Ignored));
    for odd in [f32::NAN, -1.0, 2.0] {
        let judged = world.judge_fill(&member(DRIVER_ID), (id.get(), odd), OPEN, now);
        assert!(matches!(judged, Judged::Ignored), "{odd}");
    }
}

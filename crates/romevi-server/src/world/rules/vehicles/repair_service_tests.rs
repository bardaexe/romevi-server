// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own Repair at a gas station, the world's rules alone.
use std::time::Instant;

use romevi_session::condition::VehicleCondition;
use romevi_session::entity::{EntityId, FULL_HEALTH};
use romevi_session::{PlayerId, Transform};

use crate::world::World;
use crate::world::features::rules::Scope;
use crate::world::routing::Sky;
use crate::world::vehicles::stations::A_STATION;

use super::repair_service::{REPAIR_EVERY, REPAIR_SERVICE, StationRepair};
use super::state_tests::{car, member, world};

/// The player whose game simulates the tests' car, and another.
const DRIVER_ID: u64 = 1;
const OTHER_ID: u64 = 2;
/// Both switches on, as the owner has them.
const OPEN: StationRepair = StationRepair {
    stations: true,
    service: true,
};

fn stand(world: &mut World<()>, player: u64, position: [f32; 3]) {
    let player = world.players.get_mut(&PlayerId::new(player)).unwrap();
    player.motion.as_mut().unwrap().transform = Some(Transform::new(position, 0.0).unwrap());
}

/// The driver's car at a station with a door off and its engine low, the driver beside it.
fn at_the_station(now: Instant) -> (World<()>, EntityId) {
    let mut world = world(now);
    let id = car(&mut world);
    let moved = world.entities.decide_body(id, |body| {
        body.position = A_STATION;
        body.engine = 200.0;
    });
    moved.unwrap();
    let broken = VehicleCondition {
        doors_off: 0b1,
        ..VehicleCondition::default()
    };
    world.set_condition(id, broken).unwrap();
    stand(&mut world, DRIVER_ID, A_STATION);
    (world, id)
}

/// How often the server has repaired vehicle `id`.
fn repairs(world: &World<()>, id: EntityId) -> u8 {
    world.vehicle_state(id).unwrap().condition.repairs
}

#[test]
fn a_repair_at_a_station_mends_the_car_for_every_game() {
    let now = Instant::now();
    let (mut world, id) = at_the_station(now);
    let before = repairs(&world, id);
    let told = world.judge_repair_service(&member(DRIVER_ID), id.get(), true, now);
    assert_eq!(repairs(&world, id), before.wrapping_add(1));
    let held = world.vehicle_state(id).unwrap().condition;
    assert!(held.whole(), "no part broken: {held:?}");
    let body = world.entities.get(id).unwrap().body.unpack().unwrap();
    assert_eq!((body.engine, body.body), (FULL_HEALTH, FULL_HEALTH));
    let [(_, heard)] = told.resources.as_slice() else {
        panic!("one event: {:?}", told.resources);
    };
    assert_eq!(heard.name, "romevi:vehicleConditionChanged");
}

#[test]
fn the_buyer_need_not_simulate_the_car() {
    let now = Instant::now();
    let (mut world, id) = at_the_station(now);
    stand(&mut world, OTHER_ID, A_STATION);
    let before = repairs(&world, id);
    world.judge_repair_service(&member(OTHER_ID), id.get(), true, now);
    assert_eq!(repairs(&world, id), before.wrapping_add(1));
}

#[test]
fn it_counts_once_in_a_while() {
    let now = Instant::now();
    let (mut world, id) = at_the_station(now);
    let before = repairs(&world, id);
    world.judge_repair_service(&member(DRIVER_ID), id.get(), true, now);
    let again = world.judge_repair_service(&member(OTHER_ID), id.get(), true, now);
    assert!(again.resources.is_empty() && again.orders.is_empty());
    assert_eq!(repairs(&world, id), before.wrapping_add(1), "once");
    world.judge_repair_service(&member(DRIVER_ID), id.get(), true, now + REPAIR_EVERY);
    assert_eq!(repairs(&world, id), before.wrapping_add(2));
}

#[test]
fn nothing_counts_closed_away_from_a_station_moving_far_or_wrecked() {
    let now = Instant::now();
    let far = A_STATION.map(|along| along + 100.0);
    let counts = |open: bool, change: &dyn Fn(&mut World<()>, EntityId)| {
        let (mut world, id) = at_the_station(now);
        change(&mut world, id);
        let before = repairs(&world, id);
        world.judge_repair_service(&member(DRIVER_ID), id.get(), open, now);
        repairs(&world, id) != before
    };
    assert!(counts(true, &|_, _| {}));
    assert!(!counts(false, &|_, _| {}), "a switch is off");
    assert!(!counts(true, &|world, id| {
        let moved = world.entities.decide_body(id, |body| body.position = far);
        moved.unwrap();
        stand(world, DRIVER_ID, far);
    }));
    assert!(!counts(true, &|world, id| {
        let moved = world
            .entities
            .decide_body(id, |body| body.velocity = [10.0, 0.0, 0.0]);
        moved.unwrap();
    }));
    assert!(!counts(true, &|world, _| stand(world, DRIVER_ID, far)));
    assert!(!counts(true, &|world, id| {
        world.wreck_vehicle(id).unwrap();
    }));
}

#[test]
fn an_unknown_entity_or_a_seat_not_held_changes_nothing() {
    let now = Instant::now();
    let (mut world, id) = at_the_station(now);
    let before = repairs(&world, id);
    for entity in [0, id.get() + 1] {
        let told = world.judge_repair_service(&member(DRIVER_ID), entity, true, now);
        assert!(told.resources.is_empty());
    }
    let mut stranger = member(DRIVER_ID);
    stranger.connection += 1;
    world.judge_repair_service(&stranger, id.get(), true, now);
    assert_eq!(repairs(&world, id), before);
}

#[test]
fn a_health_rise_at_an_open_station_may_be_its_repair() {
    let now = Instant::now();
    let (mut world, id) = at_the_station(now);
    let driver = PlayerId::new(DRIVER_ID);
    assert!(world.repair_at_station_likely(driver, id, OPEN));
    let closed = StationRepair {
        service: false,
        ..OPEN
    };
    assert!(!world.repair_at_station_likely(driver, id, closed));
    // A resource's rule for this player wins over the owner's.
    let sky = (Sky::NOON, now);
    let off = (Scope::Player(driver), REPAIR_SERVICE, Some(false));
    world.set_game_system("shop", off, sky).unwrap();
    assert!(!world.repair_at_station_likely(driver, id, OPEN));
    let on = (Scope::Player(driver), REPAIR_SERVICE, Some(true));
    world.set_game_system("shop", on, sky).unwrap();
    assert!(world.repair_at_station_likely(driver, id, OPEN));
    // Away from a station it is a game's own repair.
    stand(&mut world, DRIVER_ID, A_STATION.map(|along| along + 100.0));
    assert!(!world.repair_at_station_likely(driver, id, OPEN));
}

#[test]
fn the_switches_are_read_by_their_names() {
    let both = StationRepair::of(|name| Some(name != "nothing"));
    assert!(both.open());
    let unknown = StationRepair::of(|_| None);
    assert!(!unknown.open());
    let no_stations = StationRepair::of(|name| Some(name == REPAIR_SERVICE));
    assert!(!no_stations.open());
}

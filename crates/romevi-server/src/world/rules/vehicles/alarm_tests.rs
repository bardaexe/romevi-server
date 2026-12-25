// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Car alarms (protocol 45), the world's rules alone: who may start and end one, the events, and
//! the server's own ends.
use std::time::{Duration, Instant};

use romevi_session::entity::{Body, EntityId, Kind};
use romevi_session::{DRIVER, Error, PlayerId, Transform};
use serde_json::{Value, json};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{Origin, Refusal};
use crate::world::roster::Requester;
use crate::world::vehicles::alarms::{ALARM_CLAIM_RANGE, ALARM_LONGEST};

use super::state_tests::{car, member, world};

/// The player whose game simulates the tests' car, and another, near it.
const DRIVER_ID: u64 = 1;
const OTHER_ID: u64 = 2;

/// The alarm events among `decisions`: their source and body.
fn told(decisions: &Decisions) -> Vec<(u64, Value)> {
    decisions
        .resources
        .iter()
        .filter(|(_, event)| event.name == "romevi:vehicleAlarmChanged")
        .map(|(source, event)| (*source, event.args[0].clone()))
        .collect()
}

fn change(car: EntityId, on: bool, reason: &str) -> Value {
    json!({"vehicle": car.get(), "on": on, "reason": reason})
}

/// `id`'s game says `car`'s alarm is `on`.
fn say(world: &mut World<()>, id: u64, car: EntityId, on: bool, now: Instant) -> Decisions {
    world.said_alarm(&member(id), (car.get(), on), now).unwrap()
}

/// Player `id` stands at `at`.
fn stand(world: &mut World<()>, id: u64, at: [f32; 3]) {
    let player = world.players.get_mut(&PlayerId::new(id)).unwrap();
    player.motion.as_mut().unwrap().transform = Some(Transform::new(at, 0.0).unwrap());
}

/// A resource turns an alarm on and off: the detail has it, and each change is told once, with
/// no player as its source.
#[test]
fn a_resource_starts_and_ends_an_alarm_and_each_change_is_told_once() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    assert_eq!(world.alarm_of(car), Some(false));
    let on = world.set_alarm(car, true, now).unwrap();
    assert_eq!(told(&on), [(0, change(car, true, "resource"))]);
    assert_eq!(world.alarm_of(car), Some(true));
    let packed = world.entities.get(car).unwrap().packed();
    assert!(packed.detail.vehicle_detail().alarm);
    assert!(told(&world.set_alarm(car, true, now).unwrap()).is_empty());
    let off = world.set_alarm(car, false, now).unwrap();
    assert_eq!(told(&off), [(0, change(car, false, "resource"))]);
    assert!(told(&world.set_alarm(car, false, now).unwrap()).is_empty());
    assert_eq!(world.alarm_of(car), Some(false));
}

/// A wreck's alarm does not start, and a ped has none.
#[test]
fn a_wreck_s_alarm_does_not_start_and_a_ped_has_none() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    world.entities.wreck_reported(car).unwrap();
    assert!(matches!(
        world.set_alarm(car, true, now),
        Err(Refusal::Destroyed)
    ));
    assert!(world.set_alarm(car, false, now).is_ok());
    let ped = world
        .entities
        .create(
            Kind::Ped,
            1,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap();
    assert!(matches!(
        world.set_alarm(ped, true, now),
        Err(Refusal::Unknown)
    ));
    assert_eq!(world.alarm_of(ped), None);
    assert!(told(&say(&mut world, DRIVER_ID, car, true, now)).is_empty());
}

/// A game's "it went off" is taken from the simulating game, from a seated player's and from a
/// player's near it; the source is that player.
#[test]
fn a_game_s_alarm_is_taken_from_the_simulator_a_rider_or_a_player_near() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    let said = say(&mut world, DRIVER_ID, car, true, now);
    assert_eq!(told(&said), [(DRIVER_ID, change(car, true, "game"))]);
    world.set_alarm(car, false, now).unwrap();
    let said = say(&mut world, OTHER_ID, car, true, now);
    assert_eq!(told(&said), [(OTHER_ID, change(car, true, "game"))]);
    world.set_alarm(car, false, now).unwrap();
    // Far off, but in the car.
    stand(&mut world, OTHER_ID, [ALARM_CLAIM_RANGE * 3.0, 0.0, 0.0]);
    world
        .entities
        .sit(PlayerId::new(OTHER_ID), car, DRIVER, None, true, now)
        .unwrap();
    assert!(!told(&say(&mut world, OTHER_ID, car, true, now)).is_empty());
}

/// Not from a player out of range, in another routing bucket, or not on their seat's connection.
#[test]
fn a_game_s_alarm_is_not_taken_from_far_another_bucket_or_another_connection() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    stand(&mut world, OTHER_ID, [ALARM_CLAIM_RANGE + 1.0, 0.0, 0.0]);
    assert!(told(&say(&mut world, OTHER_ID, car, true, now)).is_empty());
    stand(&mut world, OTHER_ID, [ALARM_CLAIM_RANGE - 1.0, 0.0, 0.0]);
    world.entities.get_mut(car).unwrap().bucket = 5;
    assert!(told(&say(&mut world, OTHER_ID, car, true, now)).is_empty());
    world.entities.get_mut(car).unwrap().bucket = 0;
    let stranger = Requester {
        id: PlayerId::new(OTHER_ID),
        connection: 7,
    };
    assert!(matches!(
        world.said_alarm(&stranger, (car.get(), true), now),
        Err(Error::Key)
    ));
    assert_eq!(world.alarm_of(car), Some(false));
    // A number that is no vehicle is let go.
    assert!(told(&say(&mut world, OTHER_ID, car, true, now)).len() == 1);
    assert!(
        world
            .said_alarm(&member(OTHER_ID), (u32::MAX, true), now)
            .is_ok()
    );
}

/// A game's "it ran out" is taken only from the simulating game.
#[test]
fn only_the_simulating_game_ends_an_alarm() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    world.set_alarm(car, true, now).unwrap();
    assert!(told(&say(&mut world, OTHER_ID, car, false, now)).is_empty());
    assert_eq!(world.alarm_of(car), Some(true));
    let ended = say(&mut world, DRIVER_ID, car, false, now);
    assert_eq!(told(&ended), [(DRIVER_ID, change(car, false, "game"))]);
    assert_eq!(world.alarm_of(car), Some(false));
}

/// An alarm nobody ends is ended after the longest time, as a timeout; one that ended normally
/// leaves nothing to end, and saying it again does not make it last longer.
#[test]
fn an_alarm_nobody_ends_times_out_once() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    world.set_alarm(car, true, now).unwrap();
    let later = now + ALARM_LONGEST / 2;
    assert!(told(&say(&mut world, OTHER_ID, car, true, later)).is_empty());
    assert!(told(&world.end_stale_alarms(later)).is_empty());
    let late = now + ALARM_LONGEST;
    assert_eq!(
        told(&world.end_stale_alarms(late)),
        [(0, change(car, false, "timeout"))]
    );
    assert_eq!(world.alarm_of(car), Some(false));
    assert!(told(&world.end_stale_alarms(late + ALARM_LONGEST)).is_empty());
    world.set_alarm(car, true, late).unwrap();
    say(&mut world, DRIVER_ID, car, false, late);
    assert!(world.alarms.is_empty());
    assert!(told(&world.end_stale_alarms(late + ALARM_LONGEST)).is_empty());
}

/// A wreck's alarm ends at the next round, as destroyed; a removed vehicle leaves no entry.
#[test]
fn a_wreck_s_alarm_ends_and_a_removed_vehicle_s_is_forgotten() {
    let now = Instant::now();
    let mut world = world(now);
    let wreck = car(&mut world);
    let gone = car(&mut world);
    world.set_alarm(wreck, true, now).unwrap();
    world.set_alarm(gone, true, now).unwrap();
    world.entities.wreck_reported(wreck).unwrap();
    world.entities.remove(gone);
    let soon = now + Duration::from_secs(1);
    assert_eq!(
        told(&world.end_stale_alarms(soon)),
        [(0, change(wreck, false, "destroyed"))]
    );
    assert!(world.alarms.is_empty());
}

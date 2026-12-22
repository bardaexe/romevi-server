// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds that ride with a player, and a place given to a walking ped.
use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Task};
use romevi_session::{DRIVER, Error, PlayerId};

use crate::world::World;
use crate::world::entities::{Refusal, SEAT_REACH, holder};
use crate::world::rules::tests::{LIMITS, MODEL, member, world};

/// A world with player 1, a ped and a car beside them; the ped rides with player 1, and
/// player 1's game simulates it.
fn riding(now: Instant) -> (World<()>, EntityId, EntityId) {
    let mut world = world(&[(1, [0.0; 3])], now);
    let (ped, _) = world
        .create_ped("escort", MODEL, ([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    world.give_task(ped, Task::Ride { player: 1 }, now).unwrap();
    world.entities.hand(ped, Some(PlayerId::new(1)));
    (world, ped, car)
}

fn ride(world: &mut World<()>, ped: EntityId, car: EntityId, seat: i8) -> Result<(), Error> {
    let now = Instant::now();
    let (ped, car) = (ped.get(), car.get());
    world.ride_seat(&member(1), (ped, car, seat), now).map(drop)
}

#[test]
fn a_riding_ped_takes_a_free_passenger_seat_only_in_its_player_s_vehicle() {
    let now = Instant::now();
    let (mut world, ped, car) = riding(now);
    // The player is on foot: no seat.
    ride(&mut world, ped, car, 0).unwrap();
    assert_eq!(world.entities.seat_of(holder(ped)), None);
    let player = PlayerId::new(1);
    world
        .entities
        .sit(player, car, DRIVER, Some([2.0, 0.0, 0.0]), false, now)
        .unwrap();
    // Never the driver's seat; a passenger's is given.
    ride(&mut world, ped, car, DRIVER).unwrap();
    assert_eq!(world.entities.seat_of(holder(ped)), None);
    ride(&mut world, ped, car, 0).unwrap();
    assert_eq!(world.entities.seat_of(holder(ped)), Some((car, 0)));
    // Too far to walk in: no seat, as for a player.
    world.entities.leave(holder(ped));
    world
        .place_entity(ped, [2.0 + SEAT_REACH + 1.0, 0.0, 0.0], now)
        .unwrap();
    world.give_task(ped, Task::Ride { player: 1 }, now).unwrap();
    ride(&mut world, ped, car, 0).unwrap();
    assert_eq!(world.entities.seat_of(holder(ped)), None);
    // A stranger's game is not asked.
    assert!(matches!(
        world.ride_seat(&member(2), (ped.get(), car.get(), 1), now),
        Err(Error::Key)
    ));
}

#[test]
fn a_riding_ped_gets_out_when_its_player_does() {
    let now = Instant::now();
    let (mut world, ped, car) = riding(now);
    let player = PlayerId::new(1);
    world
        .entities
        .sit(player, car, DRIVER, Some([2.0, 0.0, 0.0]), false, now)
        .unwrap();
    ride(&mut world, ped, car, 0).unwrap();
    assert!(world.keep_riders().is_empty());
    world.entities.leave(player);
    assert_eq!(world.keep_riders().len(), 1);
    assert_eq!(world.entities.seat_of(holder(ped)), None);
}

#[test]
fn a_ride_with_no_player_or_an_entity_is_refused() {
    let now = Instant::now();
    let (mut world, ped, car) = riding(now);
    assert!(matches!(
        world.give_task(
            ped,
            Task::Ride {
                player: u64::from(car.get())
            },
            now
        ),
        Err(Refusal::State)
    ));
    assert!(matches!(
        world.give_task(ped, Task::Ride { player: 0 }, now),
        Err(Refusal::State)
    ));
}

#[test]
fn a_place_given_to_a_walking_ped_ends_its_walk_and_not_a_turn() {
    let now = Instant::now();
    let (mut world, ped, _) = riding(now);
    let task = |world: &World<()>| world.entities.get(ped).unwrap().ped().unwrap().task.clone();
    world.place_entity(ped, [5.0, 5.0, 0.0], now).unwrap();
    assert_eq!(task(&world), Task::Stand);
    assert_eq!(world.entities.get(ped).unwrap().position(), [5.0, 5.0, 0.0]);
    let turn = Task::turn(90.0).unwrap();
    world.give_task(ped, turn.clone(), now).unwrap();
    world.place_entity(ped, [6.0, 5.0, 0.0], now).unwrap();
    assert_eq!(task(&world), turn);
}

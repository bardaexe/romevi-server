// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's state in its detail (protocol 28), the world's rules alone: the engine lock.
use std::time::Instant;

use romevi_session::entity::{Body, Detail, EntityId, Kind, PackedBody, Report, status};
use romevi_session::{Motion, Player, PlayerId, Transform};

use crate::world::World;
use crate::world::entities::{Origin, Refusal};
use crate::world::roster::Seat;

/// A model no game would make, for the tests' cars.
const MODEL: u64 = 0x0123_4567_89AB_CDEF;
/// The player whose game simulates the tests' car.
const DRIVER_ID: u64 = 1;
/// Another player, near.
const OTHER_ID: u64 = 2;

/// A world of two players at the map's centre, connected and loaded.
pub(super) fn world(now: Instant) -> World<()> {
    let mut world = World::new();
    for id in [DRIVER_ID, OTHER_ID] {
        let id = PlayerId::new(id);
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(Transform::new([0.0; 3], 0.0).unwrap()),
                }),
            },
        );
        let mut seat = Seat::new((), connection(id), now);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
    }
    world
}

pub(super) fn connection(id: PlayerId) -> u64 {
    id.get() + 100
}

/// A resource's car, simulated by [`DRIVER_ID`]'s game.
pub(super) fn car(world: &mut World<()>) -> EntityId {
    let car = world
        .entities
        .create(
            Kind::Vehicle,
            MODEL,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap();
    world.entities.hand(car, Some(PlayerId::new(DRIVER_ID)));
    car
}

/// The simulating game's report of `car` with `flags`, in its sync numbered `sequence`.
fn report(world: &mut World<()>, car: EntityId, flags: u16, sequence: u32) -> bool {
    let generation = world.entities.get(car).unwrap().generation;
    let body = PackedBody::pack(&Body {
        flags,
        ..Body::at([1.0, 0.0, 0.0], 0.0)
    })
    .unwrap();
    world.entities.report(
        PlayerId::new(DRIVER_ID),
        sequence,
        &Report {
            id: car,
            generation,
            body,
        },
    )
}

fn flags(world: &World<()>, car: EntityId) -> u16 {
    world.entities.get(car).unwrap().body.flags
}

#[test]
fn a_vehicle_with_nothing_decided_has_no_detail() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    assert_eq!(world.entities.get(car).unwrap().detail, Detail::None);
    world.lock_engine(car, true).unwrap();
    assert_ne!(world.entities.get(car).unwrap().detail, Detail::None);
    world.lock_engine(car, false).unwrap();
    assert_eq!(world.entities.get(car).unwrap().detail, Detail::None);
}

#[test]
fn a_locked_engine_is_off_in_what_the_server_holds_until_unlocked() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    assert!(report(&mut world, car, status::ENGINE | status::LIGHTS, 1));
    assert_ne!(flags(&world, car) & status::ENGINE, 0);
    // Locking turns it off by the server's word: a new generation the simulator takes up.
    let generation = world.entities.get(car).unwrap().generation;
    world.lock_engine(car, true).unwrap();
    assert_eq!(
        world.vehicle_state(car).map(|v| v.engine_locked),
        Some(true)
    );
    assert_eq!(flags(&world, car) & status::ENGINE, 0);
    assert_ne!(world.entities.get(car).unwrap().generation, generation);
    assert!(
        world
            .entities
            .get(car)
            .unwrap()
            .packed()
            .detail
            .vehicle_detail()
            .engine_locked
    );
    // A report that has it running is stored without it; the rest of its flags stay.
    assert!(report(&mut world, car, status::ENGINE | status::LIGHTS, 2));
    assert_eq!(flags(&world, car), status::LIGHTS);
    // A resource cannot start it.
    assert_eq!(world.set_engine_on(car, true), Err(Refusal::EngineLocked));
    assert_eq!(world.set_engine_on(car, false), Ok(()));
    // Unlocked, a report's running engine is taken again, and a resource may start it.
    world.lock_engine(car, false).unwrap();
    assert!(report(&mut world, car, status::ENGINE, 3));
    assert_ne!(flags(&world, car) & status::ENGINE, 0);
    assert_eq!(world.set_engine_on(car, true), Ok(()));
    // Locking an engine that is off changes nothing the simulator must take up.
    world.set_engine_on(car, false).unwrap();
    let generation = world.entities.get(car).unwrap().generation;
    world.lock_engine(car, true).unwrap();
    assert_eq!(world.entities.get(car).unwrap().generation, generation);
}

#[test]
fn only_a_vehicle_s_engine_is_locked() {
    let now = Instant::now();
    let mut world = world(now);
    let gone = EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE) + 99).unwrap();
    assert_eq!(world.lock_engine(gone, true), Err(Refusal::Unknown));
    assert_eq!(world.set_engine_on(gone, true), Err(Refusal::Unknown));
    let ped = world
        .entities
        .create(
            Kind::Ped,
            MODEL,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap();
    assert_eq!(world.lock_engine(ped, true), Err(Refusal::Unknown));
}

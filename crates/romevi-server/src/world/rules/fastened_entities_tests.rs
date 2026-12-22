// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fastening objects and vehicles (`object:AttachTo`, `vehicle:AttachTo`) as the world's rules
//! decide it: what may be fastened, who simulates it, where the server has it, whose view shows
//! it, and every ending.
use std::time::Instant;

use romevi_session::entity::{Body, EntityId, ObjectDetail, Role, object_flag};
use romevi_session::order::Fastened;
use romevi_session::{DRIVER, Motion, Order, PlayerId, Transform};

use super::tests::{LIMITS, MODEL, moment, world};
use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{Lifetimes, MAINTAIN_EVERY};
use crate::world::fastenings::{ENTITY_DETACHED, FOLLOW_EVERY, How};
use crate::world::sight::{Settings, Subject};
use crate::world::views::Viewer;

/// Fastened a metre in front, turned a quarter.
const HOW: How = How {
    bone: 0,
    offset: [0.0, 1.0, 0.0],
    rotation: [0.0, 0.0, 90.0],
    collision: false,
};
const HOLDER: u64 = 1;
const WATCHER: u64 = 2;

fn player(id: u64) -> PlayerId {
    PlayerId::new(id)
}

/// Two players five metres apart, in the world and heard from at `now`.
fn two(now: Instant) -> World<()> {
    let mut world = world(&[(HOLDER, [0.0; 3]), (WATCHER, [5.0, 0.0, 0.0])], now);
    for seat in world.seats.values_mut() {
        seat.heard = Some(now);
    }
    world
}

fn prop(world: &mut World<()>) -> EntityId {
    let detail = ObjectDetail::new(Role::Prop, 0);
    world
        .create_object(
            "test",
            (MODEL, [0.5, 0.0, 0.0], 0.0),
            (detail, None),
            LIMITS,
        )
        .unwrap()
        .0
}

fn car(world: &mut World<()>, x: f32) -> EntityId {
    let body = Body::at([x, 0.0, 0.0], 0.0);
    world
        .create_vehicle("test", MODEL, &body, LIMITS)
        .unwrap()
        .0
}

fn attach(
    world: &mut World<()>,
    subject: EntityId,
    target: u64,
) -> Result<Decisions, &'static str> {
    world.attach_entity(subject, target, HOW, false)
}

fn step_to(world: &mut World<()>, id: u64, at: [f32; 3]) {
    world.players.get_mut(&player(id)).unwrap().motion = Some(Motion {
        sequence: 2,
        transform: Some(Transform::new(at, 0.0).unwrap()),
    });
    world.file_player(player(id));
}

fn place(world: &World<()>, id: EntityId) -> [f32; 3] {
    world.entities.get(id).unwrap().position()
}

/// The reasons `Entity.OnDetached` heard.
fn reasons(decisions: &Decisions) -> Vec<&str> {
    decisions
        .resources
        .iter()
        .filter(|(_, event)| event.name == ENTITY_DETACHED)
        .filter_map(|(_, event)| event.args[0]["reason"].as_str())
        .collect()
}

/// Whether the watcher's view lists `id`.
fn watched(world: &World<()>, id: EntityId, now: Instant) -> bool {
    let mut viewer = Viewer::default();
    let mut parts = world.view_parts(player(WATCHER), true, moment(now));
    parts.view(&mut viewer, &Settings::default(), 0);
    viewer.listed().1.contains(&id)
}

#[test]
fn a_prop_or_a_car_is_fastened_and_a_ped_a_pickup_and_a_door_are_not() {
    let now = Instant::now();
    let mut world = two(now);
    let (ped, _) = world
        .create_ped("test", MODEL, ([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    assert_eq!(attach(&mut world, ped, HOLDER).err(), Some("invalid"));
    let pickup = ObjectDetail::new(Role::Pickup, object_flag::FROZEN);
    let (pickup, _) = world
        .create_object("test", (MODEL, [0.0; 3], 0.0), (pickup, None), LIMITS)
        .unwrap();
    assert_eq!(attach(&mut world, pickup, HOLDER).err(), Some("invalid"));
    let prop = prop(&mut world);
    assert_eq!(attach(&mut world, prop, 9).err(), Some("gone"));
    let far = car(&mut world, 90.0);
    assert_eq!(attach(&mut world, far, HOLDER).err(), Some("too-far"));
    let own = u64::from(prop.get());
    assert_eq!(attach(&mut world, prop, own).err(), Some("invalid"));

    let truck = car(&mut world, 3.0);
    let towed = car(&mut world, 9.0);
    attach(&mut world, towed, truck.get().into()).unwrap();
    // What hangs on the towed car hangs on the truck; the truck on the car would be a ring.
    attach(&mut world, prop, towed.get().into()).unwrap();
    let ring = attach(&mut world, truck, towed.get().into());
    assert_eq!(ring.err(), Some("invalid"));
    assert_eq!(
        world.fastened_from(truck.get().into()),
        [u64::from(towed.get())]
    );
}

#[test]
fn nobody_simulates_what_is_fastened_not_even_a_driver_and_the_next_game_takes_it_let_go() {
    let start = Instant::now();
    let mut world = two(start);
    let (truck, towed) = (car(&mut world, 1.0), car(&mut world, 8.0));
    let mut round = 0;
    let mut simulator = |world: &mut World<()>| {
        round += 1;
        let now = start + MAINTAIN_EVERY * round;
        for seat in world.seats.values_mut() {
            seat.heard = Some(now);
        }
        world.maintain_entities(now, false, Lifetimes::default);
        world
            .entities
            .get(towed)
            .unwrap()
            .simulator
            .map(PlayerId::get)
    };
    assert_eq!(simulator(&mut world), Some(WATCHER));
    attach(&mut world, towed, truck.get().into()).unwrap();
    assert_eq!(world.entities.get(towed).unwrap().simulator, None);
    // Someone at its wheel drives nothing.
    world
        .entities
        .sit(player(WATCHER), towed, DRIVER, None, true, start)
        .unwrap();
    assert_eq!(simulator(&mut world), None);
    let before = world.entities.get(towed).unwrap().generation;
    world
        .detach_entity(towed, crate::world::fastenings::Ended::Detached, start)
        .unwrap();
    // Behind the truck as it hung, turned as it was, and new to every game.
    assert_eq!(place(&world, towed), [1.0, 1.0, 0.0]);
    let entity = world.entities.get(towed).unwrap();
    assert_eq!(entity.body.unpack().unwrap().heading(), 90.0);
    assert_ne!(entity.generation, before);
    assert_eq!(simulator(&mut world), Some(WATCHER));
}

#[test]
fn it_follows_its_target_and_is_seen_exactly_with_it() {
    let now = Instant::now();
    let mut world = two(now);
    let prop = prop(&mut world);
    attach(&mut world, prop, HOLDER).unwrap();
    assert!(watched(&world, prop, now));
    // A step or two moves nothing; farther, the server has it where its holder is.
    step_to(&mut world, HOLDER, [3.0, 0.0, 0.0]);
    world.settle_fastened_entities(now);
    assert_eq!(place(&world, prop), [0.5, 0.0, 0.0]);
    step_to(&mut world, HOLDER, [30.0, 0.0, 0.0]);
    world.settle_fastened_entities(now + FOLLOW_EVERY);
    assert_eq!(place(&world, prop), [30.0, 0.0, 0.0]);
    // Its holder hidden, it would tell where they are.
    let holder = Subject::Player(player(HOLDER));
    world.set_hidden(holder, "admin", true).unwrap();
    assert!(!watched(&world, prop, now));
    world.set_hidden(holder, "admin", false).unwrap();
    assert!(watched(&world, prop, now));
    // And hidden itself, it is not shown with a holder who is.
    world
        .set_hidden(Subject::Entity(prop), "admin", true)
        .unwrap();
    assert!(!watched(&world, prop, now));
}

#[test]
fn every_ending_is_heard_and_a_deleted_prop_is_forgotten() {
    let mut now = Instant::now();
    let mut world = two(now);
    let mut settle = |world: &mut World<()>| {
        now += FOLLOW_EVERY;
        world.settle_fastened_entities(now)
    };
    let first = prop(&mut world);
    attach(&mut world, first, HOLDER).unwrap();
    assert!(reasons(&settle(&mut world)).is_empty());
    // Moved by a resource.
    let moved = world
        .place_entity(first, [2.0, 2.0, 0.0], Instant::now())
        .unwrap();
    assert_eq!(reasons(&moved), ["moved"]);
    assert_eq!(place(&world, first), [2.0, 2.0, 0.0]);
    // Deleted: forgotten, and the games are told the list without it.
    attach(&mut world, first, HOLDER).unwrap();
    world.delete_entity(first).unwrap();
    assert!(reasons(&settle(&mut world)).is_empty());
    assert!(world.fastened_from(HOLDER).is_empty());
    let told = world.settle_fastening(player(WATCHER), Instant::now());
    assert_eq!(told.everyone, [Order::Fastened(Fastened::default())]);
    // The holder left.
    let second = prop(&mut world);
    attach(&mut world, second, HOLDER).unwrap();
    world.remove(player(HOLDER));
    let gone = settle(&mut world);
    assert_eq!(reasons(&gone), ["target-gone"]);
    assert!(gone.resources[0].1.args[0]["target"].is_null());
    assert!(world.entities.get(second).unwrap().simulated());
}

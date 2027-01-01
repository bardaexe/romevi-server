// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reviving a dead ped (`World::revive_ped`), and the relationship table when a resource stops.
use std::time::{Duration, Instant};

use romevi_session::entity::{Body, Kind, Task, ped, take};

use crate::world::World;
use crate::world::entities::{Happening, Lifetimes, Refusal};

use super::tests::{LIMITS, MODEL, names, world};

/// The owner's `ped_dead_remove_seconds` in these tests.
const DEAD_FOR: Duration = Duration::from_secs(60);

fn lifetimes() -> Lifetimes {
    Lifetimes {
        dead: Some(DEAD_FOR),
        ..Lifetimes::default()
    }
}

/// A ped of the "gang" resource, killed at `now`.
fn dead_ped(world: &mut World<()>) -> romevi_session::entity::EntityId {
    let (ped, _) = world
        .create_ped("gang", MODEL, ([0.0; 3], 0.0), LIMITS)
        .unwrap();
    world.set_ped_armour(ped, 40.0).unwrap();
    world.set_ped_health(ped, 0.0).unwrap();
    assert!(world.entities.get(ped).unwrap().dead());
    ped
}

#[test]
fn a_dead_ped_revived_lives_with_the_health_given_or_its_maximum_and_stands() {
    let now = Instant::now();
    let mut world = world(&[], now);
    let ped = dead_ped(&mut world);
    let before = world.entities.get(ped).unwrap().ped().unwrap().task_number;
    let generation = world.entities.get(ped).unwrap().generation;
    let decisions = world.revive_ped(ped, Some(120.0), now).unwrap();
    let entity = world.entities.get(ped).unwrap();
    assert!(!entity.dead());
    assert_eq!(entity.health().0, 120.0);
    assert_eq!(entity.armour(), 0.0);
    let detail = entity.ped().unwrap();
    assert_eq!(detail.task, Task::Stand);
    assert_eq!(detail.task_number, before.wrapping_add(1));
    // Its simulating game takes the health up: a new generation.
    assert_ne!(entity.generation, generation);
    assert!(entity.take.has(take::ENGINE_HEALTH));
    // Resources hear it once.
    assert_eq!(names(&decisions.resources), ["romevi:pedRevived"]);
    assert_eq!(
        decisions.resources[0].1.args[0],
        serde_json::json!({"ped": ped.get()})
    );
    // Without a health: its maximum; more than its maximum or less than 1 is held to them.
    for (asked, got) in [(None, 200.0), (Some(5000.0), 200.0), (Some(0.0), 1.0)] {
        world.set_ped_health(ped, 0.0).unwrap();
        world.revive_ped(ped, asked, now).unwrap();
        assert_eq!(
            world.entities.get(ped).unwrap().health().0,
            got,
            "{asked:?}"
        );
    }
}

#[test]
fn a_revived_ped_is_not_removed_as_dead() {
    let start = Instant::now();
    let mut world = world(&[], start);
    let ped = dead_ped(&mut world);
    world.entities.maintain(start, &[], lifetimes());
    let later = start + DEAD_FOR / 2;
    world.revive_ped(ped, None, later).unwrap();
    world.entities.maintain(later, &[], lifetimes());
    let happened = world
        .entities
        .maintain(start + DEAD_FOR * 2, &[], lifetimes());
    assert!(
        happened
            .iter()
            .all(|h| !matches!(h, Happening::Removed { .. })),
        "{happened:?}"
    );
    assert!(world.entities.get(ped).is_some());
}

#[test]
fn a_living_ped_a_vehicle_and_a_bad_health_are_refused() {
    let now = Instant::now();
    let mut world = world(&[], now);
    let (alive, _) = world
        .create_ped("gang", MODEL, ([0.0; 3], 0.0), LIMITS)
        .unwrap();
    assert_eq!(
        world.revive_ped(alive, None, now).err(),
        Some(Refusal::State)
    );
    assert_eq!(world.entities.get(alive).unwrap().health().0, 200.0);
    let (car, _) = world
        .create_vehicle("gang", MODEL, &Body::at([0.0; 3], 0.0), LIMITS)
        .unwrap();
    world
        .entities
        .decide_body(car, |body| body.flags |= ped::DEAD)
        .unwrap();
    assert_eq!(world.entities.get(car).unwrap().kind, Kind::Vehicle);
    assert_eq!(
        world.revive_ped(car, None, now).err(),
        Some(Refusal::Unknown)
    );
    let dead = dead_ped(&mut world);
    assert_eq!(
        world.revive_ped(dead, Some(f32::NAN), now).err(),
        Some(Refusal::State)
    );
    assert!(world.entities.get(dead).unwrap().dead());
}

#[test]
fn a_ped_revived_while_nobody_simulates_it_waits_alive_for_the_next_game() {
    let start = Instant::now();
    let mut world = world(&[], start);
    let ped = dead_ped(&mut world);
    world.revive_ped(ped, Some(90.0), start).unwrap();
    for second in 1..=10 {
        let now = start + Duration::from_secs(second);
        world.entities.maintain(now, &[], lifetimes());
    }
    let entity = world.entities.get(ped).unwrap();
    assert!(entity.simulator.is_none() && !entity.dead());
    assert_eq!(entity.health().0, 90.0);
    // The game that takes it up is told the health with everything else.
    assert!(entity.take.has(take::ENGINE_HEALTH));
}

#[test]
fn peds_a_stopped_resource_s_feelings_go_and_the_empty_table_goes_to_every_game() {
    use crate::world::peds::FeelingRefusal;
    use romevi_session::Order;
    let now = Instant::now();
    let mut world = world(&[], now);
    let (ballas, _) = world.add_group("ballas", "gang").unwrap();
    let player = romevi_natives::joaat("PLAYER");
    let decisions = world
        .set_relationship(Some(5), (ballas, player), "gang")
        .unwrap();
    assert_eq!(decisions.everyone.len(), 1);
    assert_eq!(
        world
            .set_relationship(None, (ballas, player), "rescue")
            .err(),
        Some(FeelingRefusal::Held("gang".into()))
    );
    let decisions = world.resource_stopped("gang");
    let tables: Vec<_> = decisions
        .everyone
        .iter()
        .filter_map(|order| match order {
            Order::Relationships(table) => Some(table),
            _ => None,
        })
        .collect();
    assert_eq!(tables.len(), 1, "{:?}", decisions.everyone);
    assert!(tables[0].groups.is_empty() && tables[0].relations.is_empty());
    assert_eq!(world.relationship(ballas, player), None);
}

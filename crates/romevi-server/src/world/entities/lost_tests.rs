// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind};
use romevi_session::{DRIVER, PlayerId};

use super::limits::Limits;
use super::lost::LOST_BLOCK;
use super::*;

/// The streets' limits of these tests: room for everything.
const ROOMY: Limits = Limits {
    cell_peds: 16,
    cell_vehicles: 16,
    cell_parked: 16,
    player_peds: 16,
    player_vehicles: 16,
    player_parked: 16,
    closed: false,
};

fn lifetimes() -> Lifetimes {
    Lifetimes {
        streets: ROOMY,
        ..Lifetimes::default()
    }
}

fn here(id: u64, x: f32) -> Presence {
    Presence {
        id: PlayerId::new(id),
        position: Some([x, 0.0, 0.0]),
        active: true,
    }
}

/// One of the streets' own at `x`, populated by player 1's game.
fn street(registry: &mut Registry, kind: Kind, x: f32) -> EntityId {
    registry
        .create(
            kind,
            0xBEEF,
            &Body::at([x, 0.0, 0.0], 0.0),
            Origin::Street(PlayerId::new(1)),
        )
        .unwrap()
}

fn simulator(registry: &Registry, id: EntityId) -> Option<u64> {
    registry.get(id)?.simulator.map(PlayerId::get)
}

/// Three games near a pedestrian of the streets: a game that loses it hands it to another, never
/// back to one that lost it within the block, and once every game near lost it, it goes.
#[test]
fn a_lost_entity_goes_to_another_game_and_never_straight_back() {
    let start = Instant::now();
    let step = MAINTAIN_EVERY;
    let mut registry = Registry::default();
    // The ped is at 40: player 1 is 40 m off, 2 is 10 m off, 3 is 80 m off.
    let players = [here(1, 0.0), here(2, 50.0), here(3, 120.0)];
    let ped = street(&mut registry, Kind::Ped, 40.0);
    registry.hand(ped, Some(PlayerId::new(1)));
    // Another game's word changes nothing.
    assert!(
        registry
            .lost(PlayerId::new(2), ped, start)
            .unwrap()
            .is_empty()
    );
    assert_eq!(simulator(&registry, ped), Some(1));

    // Player 1's game lost it: nobody has it until the round, then another game does.
    let handed = registry.lost(PlayerId::new(1), ped, start).unwrap();
    assert!(matches!(
        handed[..],
        [Happening::Simulator { to: None, .. }]
    ));
    registry.maintain(start + step, &players, lifetimes());
    let second = simulator(&registry, ped).unwrap();
    assert_ne!(second, 1);
    // The second game lost it too: the third takes it, not the first.
    registry
        .lost(PlayerId::new(second), ped, start + step)
        .unwrap();
    registry.maintain(start + 2 * step, &players, lifetimes());
    let third = simulator(&registry, ped).unwrap();
    assert!(third != 1 && third != second);
    // The last game near lost it as well: nobody is left to show it, so it leaves the world.
    registry
        .lost(PlayerId::new(third), ped, start + 2 * step)
        .unwrap();
    registry.maintain(start + 3 * step, &players, lifetimes());
    assert!(registry.get(ped).is_none());
}

/// A game that lost an entity may have it again once the block is over, and an entity of a
/// resource that every game near lost stays in the world, simulated by nobody until then.
#[test]
fn the_block_ends_and_a_resource_s_entity_stays() {
    let start = Instant::now();
    let mut registry = Registry::default();
    let players = [here(1, 0.0)];
    let car = registry
        .create(
            Kind::Vehicle,
            0xC0FFEE,
            &Body::at([20.0, 0.0, 0.0], 0.0),
            Origin::Resource("garage".into()),
        )
        .unwrap();
    registry.maintain(start, &players, lifetimes());
    assert_eq!(simulator(&registry, car), Some(1));
    registry.lost(PlayerId::new(1), car, start).unwrap();
    registry.maintain(start + MAINTAIN_EVERY, &players, lifetimes());
    assert!(registry.get(car).is_some());
    assert_eq!(simulator(&registry, car), None);
    // The block is over: the only game near has it again.
    registry.maintain(start + LOST_BLOCK, &players, lifetimes());
    assert_eq!(simulator(&registry, car), Some(1));
}

/// A car and its driver are one: the game that lost either is not given the other, and a car a
/// player drives stays with the driver's game.
#[test]
fn a_car_and_its_people_are_lost_together_and_a_player_s_car_is_not() {
    let start = Instant::now();
    let step = MAINTAIN_EVERY;
    let mut registry = Registry::default();
    let players = [here(1, 0.0), here(2, 60.0)];
    let car = street(&mut registry, Kind::Vehicle, 30.0);
    let driver = street(&mut registry, Kind::Ped, 30.0);
    registry.sit_ped(driver, car, DRIVER, start).unwrap();
    registry.hand(car, Some(PlayerId::new(1)));
    registry.hand(driver, Some(PlayerId::new(1)));
    registry.lost(PlayerId::new(1), driver, start).unwrap();
    assert_eq!(simulator(&registry, car), None);
    registry.maintain(start + step, &players, lifetimes());
    assert_eq!(simulator(&registry, car), Some(2));
    assert_eq!(simulator(&registry, driver), Some(2));

    // A player at the wheel: their game keeps the car whatever it says.
    let taxi = street(&mut registry, Kind::Vehicle, 5.0);
    registry
        .sit(
            PlayerId::new(1),
            taxi,
            DRIVER,
            Some([5.0, 0.0, 0.0]),
            false,
            start,
        )
        .unwrap();
    assert!(
        registry
            .lost(PlayerId::new(1), taxi, start)
            .unwrap()
            .is_empty()
    );
    assert_eq!(simulator(&registry, taxi), Some(1));
}

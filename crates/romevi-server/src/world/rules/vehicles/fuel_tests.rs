// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is in a vehicle's tank, the world's rules alone.
use std::time::{Duration, Instant};

use romevi_session::order::Tank;
use romevi_session::{Order, PlayerId};

use crate::world::World;
use crate::world::entities::Refusal;
use crate::world::entities::tanks::USUAL_LITRES;

use super::fuel::{FULL_TANK_LASTS, Reading};
use super::state_tests::{car, member, world};

/// The player whose game simulates the tests' car, and another.
const DRIVER_ID: u64 = 1;
const OTHER_ID: u64 = 2;
/// The game's own use of fuel.
const AS_THE_GAME: f32 = 1.0;

/// `player`'s game says the car's level; the order `tank` it gets, if one.
fn says(
    world: &mut World<()>,
    player: u64,
    (entity, level): (u32, f32),
    fuel_use: f32,
    now: Instant,
) -> Option<f32> {
    let reading = Reading {
        entity,
        level,
        litres: 500,
    };
    let decisions = world.read_fuel(&member(player), reading, fuel_use, now);
    match decisions.orders.as_slice() {
        [] => None,
        [(to, Order::Tank(Tank { level, .. }))] => {
            assert_eq!(*to, PlayerId::new(player));
            Some(*level)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_level_is_never_raised_by_a_game() {
    let start = Instant::now();
    let mut world = world(start);
    let id = car(&mut world);
    let car = id.get();
    // The first word is what the vehicle starts with; another game's is none.
    assert_eq!(
        says(&mut world, OTHER_ID, (car, 1.0), AS_THE_GAME, start),
        None
    );
    assert_eq!(world.fuel(id), None);
    assert_eq!(
        says(&mut world, DRIVER_ID, (car, 0.5), AS_THE_GAME, start),
        None
    );
    assert_eq!(world.fuel(id), Some(100));
    let later = start + FULL_TANK_LASTS;
    assert_eq!(
        says(&mut world, DRIVER_ID, (car, 1.0), AS_THE_GAME, later),
        Some(0.5),
        "the server's level goes back"
    );
    assert_eq!(world.fuel(id), Some(100));
    for odd in [f32::NAN, -0.5, 1.5] {
        assert_eq!(
            says(&mut world, DRIVER_ID, (car, odd), AS_THE_GAME, later),
            None
        );
    }
    assert_eq!(world.fuel(id), Some(100));
}

#[test]
fn a_tank_empties_at_most_as_fast_as_the_owner_s_fuel_use_allows() {
    let start = Instant::now();
    let after = |fuel_use: f32, elapsed: Duration| {
        let mut world = world(start);
        let id = car(&mut world);
        world.set_fuel(id, 1.0, start).unwrap();
        let said = (id.get(), 0.0);
        assert_eq!(
            says(&mut world, DRIVER_ID, said, fuel_use, start + elapsed),
            None
        );
        world.fuel(id).unwrap()
    };
    assert_eq!(after(AS_THE_GAME, FULL_TANK_LASTS / 4), 150);
    assert_eq!(after(2.0, FULL_TANK_LASTS / 4), 100);
    assert_eq!(after(AS_THE_GAME, FULL_TANK_LASTS * 2), 0);
    assert_eq!(after(0.0, FULL_TANK_LASTS * 2), 200, "no fuel is used here");
}

#[test]
fn a_resource_s_word_is_taken_as_it_is() {
    let now = Instant::now();
    let mut world = world(now);
    let id = car(&mut world);
    for (level, steps) in [(0.0, 0), (1.0, 200), (0.25, 50)] {
        world.set_fuel(id, level, now).unwrap();
        assert_eq!(world.fuel(id), Some(steps));
    }
    assert_eq!(world.set_fuel(id, 1.5, now), Err(Refusal::State));
    assert_eq!(world.set_fuel(id, f32::NAN, now), Err(Refusal::State));
}

#[test]
fn a_tank_s_size_counts_once_two_accounts_games_say_it() {
    let now = Instant::now();
    let mut world = world(now);
    let id = car(&mut world);
    let model = world.entities.get(id).unwrap().model;
    says(&mut world, DRIVER_ID, (id.get(), 0.5), AS_THE_GAME, now);
    assert_eq!(
        world.known_models.tanks.litres(model),
        USUAL_LITRES,
        "no account"
    );
    for (player, litres) in [(DRIVER_ID, USUAL_LITRES), (OTHER_ID, 500)] {
        let id_of = PlayerId::new(player);
        world.seats.get_mut(&id_of).unwrap().account = Some(format!("account:{player}"));
        world.entities.hand(id, Some(id_of));
        says(&mut world, player, (id.get(), 0.5), AS_THE_GAME, now);
        assert_eq!(world.known_models.tanks.litres(model), litres);
    }
}

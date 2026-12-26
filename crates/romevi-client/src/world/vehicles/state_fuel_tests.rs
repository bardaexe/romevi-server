// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies' tanks (`super::state_fuel`) over the fake workshop: no game, the clock passed in.

use std::time::{Duration, Instant};

use romevi_session::entity::VehicleDetail;
use romevi_session::packet::ToServer;

use super::state::States;
use super::state_fuel::{FUEL_EVERY, TankReading};
use super::state_tests::{Fake, car, driven};

const GUID: u128 = 7;
/// Half a tank and a full one, in the views' steps.
const HALF: u8 = 100;
const FULL: u8 = 200;

fn holding(fuel: Option<u8>) -> VehicleDetail {
    VehicleDetail {
        fuel,
        ..VehicleDetail::default()
    }
}

/// A game whose copy's tank is read as `level` full.
fn with_tank(level: f32) -> Fake {
    let mut game = Fake::default();
    game.tank = Some(TankReading { level, litres: 50 });
    game
}

/// The steps of one copy, [`FUEL_EVERY`] apart.
struct Steps {
    states: States,
    now: Instant,
}

impl Steps {
    fn new() -> Self {
        Self {
            states: States::default(),
            now: Instant::now(),
        }
    }

    /// What is said of the tank: `(filled up, level)`.
    fn step(&mut self, game: &mut Fake, simulating: bool, view: Option<u8>) -> Vec<(bool, f32)> {
        let view = holding(view);
        let copy = if simulating {
            driven(GUID, view)
        } else {
            car(GUID, view)
        };
        let told = self.states.step(game, &[copy], self.now);
        self.now += FUEL_EVERY.max(Duration::from_secs(2));
        told.iter()
            .filter_map(|packet| match packet {
                ToServer::Fuel { level, litres, .. } => {
                    assert_eq!(*litres, 50);
                    Some((false, *level))
                }
                ToServer::FilledUp { level, .. } => Some((true, *level)),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn the_level_is_said_first_and_as_it_falls() {
    let (mut steps, mut game) = (Steps::new(), with_tank(0.5));
    assert_eq!(steps.step(&mut game, true, None), [(false, 0.5)]);
    assert!(steps.step(&mut game, true, Some(HALF)).is_empty());
    game.tank.as_mut().unwrap().level = 0.49;
    assert!(steps.step(&mut game, true, Some(HALF)).is_empty(), "little");
    game.tank.as_mut().unwrap().level = 0.4;
    assert_eq!(steps.step(&mut game, true, Some(HALF)), [(false, 0.4)]);
    assert!(game.calls.is_empty(), "nothing is put on: {:?}", game.calls);
}

#[test]
fn the_server_s_level_goes_on_every_copy_and_is_where_the_next_game_goes_on() {
    let (mut steps, mut game) = (Steps::new(), with_tank(0.9));
    assert!(steps.step(&mut game, false, Some(HALF)).is_empty());
    assert!(steps.step(&mut game, false, Some(HALF)).is_empty());
    assert_eq!(game.calls, ["fuel 7 0.5"], "once");
    // This copy went on using fuel by itself before this game took the vehicle over.
    game.tank.as_mut().unwrap().level = 0.3;
    assert!(steps.step(&mut game, true, Some(HALF)).is_empty());
    assert_eq!(game.calls, ["fuel 7 0.5", "fuel 7 0.5"]);
    // A resource fills it.
    assert!(steps.step(&mut game, true, Some(FULL)).is_empty());
    assert_eq!(game.calls.last().unwrap(), "fuel 7 1");
}

#[test]
fn a_fill_up_is_said_once_when_the_level_no_longer_rises() {
    let (mut steps, mut game) = (Steps::new(), with_tank(0.5));
    steps.step(&mut game, true, None);
    steps.step(&mut game, true, Some(HALF));
    for rising in [0.7, 0.9] {
        game.tank.as_mut().unwrap().level = rising;
        assert!(steps.step(&mut game, true, Some(HALF)).is_empty());
    }
    assert_eq!(steps.step(&mut game, true, Some(HALF)), [(true, 0.9)]);
    assert!(steps.step(&mut game, true, Some(HALF)).is_empty(), "once");
    // The server took it: the level is this game's own word, so nothing is put on.
    assert!(steps.step(&mut game, true, Some(180)).is_empty());
    assert!(game.calls.is_empty(), "{:?}", game.calls);
}

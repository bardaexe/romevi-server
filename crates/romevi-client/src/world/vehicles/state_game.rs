// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' state step in the frame (`super::state`), and the game's natives behind its
//! [`Workshop`].

use std::time::Instant;

use romevi_session::entity;
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, native};

use super::copies::Vehicles;
use super::state::{Car, Workshop};
use super::tick::vehicles_of;

/// Once a frame, after the radios: each copy given what the server keeps of its vehicle (its
/// intervals are `super::state`'s), and what to tell the server queued.
pub(super) fn states(
    game: &Game,
    vehicles: &mut Vehicles,
    entities: &[entity::Shared],
    now: Instant,
) {
    let cars: Vec<Car> = vehicles_of(entities)
        .filter_map(|shared| {
            let guid = vehicles.copies.get(&shared.id)?.body.live()?;
            Some(Car {
                id: shared.id,
                guid,
                view: shared.detail.vehicle_detail(),
            })
        })
        .collect();
    let mut workshop = GameWorkshop { game };
    let told = vehicles.states.step(&mut workshop, &cars, now);
    vehicles.outgoing.extend(told);
}

struct GameWorkshop<'g, 'a> {
    game: &'g Game<'a>,
}

impl GameWorkshop<'_, '_> {
    fn car(&self, car: u128) -> Value {
        handle(car)
    }

    /// `_SET_VEHICLE_CAN_START_ENGINE`, then the engine off at once, with "no auto start" as
    /// `no_auto_start` says (`SET_VEHICLE_ENGINE_ON`).
    fn engine(&mut self, car: u128, can_start: bool, no_auto_start: bool) {
        let vehicle = self.car(car);
        self.game.run(
            native!("_SET_VEHICLE_CAN_START_ENGINE"),
            &[vehicle.clone(), json!(can_start)],
        );
        self.game.run(
            native!("SET_VEHICLE_ENGINE_ON"),
            &[vehicle, json!(false), json!(true), json!(no_auto_start)],
        );
    }
}

impl Workshop for GameWorkshop<'_, '_> {
    fn engine_running(&mut self, car: u128) -> bool {
        self.game
            .bool(native!("GET_IS_VEHICLE_ENGINE_RUNNING"), &[self.car(car)])
    }

    fn lock_engine(&mut self, car: u128) {
        self.engine(car, false, true);
    }

    fn unlock_engine(&mut self, car: u128) {
        self.engine(car, true, false);
    }
}

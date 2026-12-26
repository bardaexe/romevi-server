// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' state step in the frame (`super::state`), and the game's natives and memory
//! behind its [`Workshop`]: the plate is in memory (`romevi_game::entities::number_plate`).

use std::time::Instant;

use romevi_game::entities::number_plate;
use romevi_game::entities::tyre_grip;
use romevi_game::hooks::decode::Memory;
use romevi_game::pools;
use romevi_session::PlayerId;
use romevi_session::entity;
use romevi_session::handling::Handling;
use romevi_session::plate::MAX_PLATE;
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, native};

use super::copies::Vehicles;
use super::state::{Car, Workshop};
use super::state_fuel::TankReading;
use super::state_plate::Reading;
use super::tick::vehicles_of;

/// Once a frame, after the radios: each copy given what the server keeps of its vehicle (its
/// intervals are `super::state`'s), and what to tell the server queued.
pub(super) fn states(
    game: &Game,
    vehicles: &mut Vehicles,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
    now: Instant,
) {
    let cars: Vec<Car> = vehicles_of(entities)
        .filter_map(|shared| {
            let guid = vehicles.copies.get(&shared.id)?.body.live()?;
            Some(Car {
                id: shared.id,
                guid,
                view: held(shared),
                simulating: me.is_some() && shared.simulator == me,
            })
        })
        .collect();
    let mut workshop = GameWorkshop { game };
    let told = vehicles.states.step(&mut workshop, &cars, now);
    vehicles.outgoing.extend(told);
}

/// What the server keeps of `shared`: held in place too while it waits for a game to simulate it.
fn held(shared: &entity::Shared) -> entity::VehicleDetail {
    let detail = shared.detail.vehicle_detail();
    entity::VehicleDetail {
        frozen: detail.frozen || crate::world::registry::waits(shared),
        ..detail
    }
}

/// `WASH_DECALS_FROM_VEHICLE`'s amount that takes every decal off: it is taken from each decal's
/// strength, which stops at 0 (`+0x39DF3A7`, `docs/design/NATIVES-TRACED.md`, "Dirt").
const WASH_ALL: f32 = 1.0;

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

    /// The copy's pool handle (entity `+0x9C`).
    fn pool_handle(&self, car: u128) -> Option<u32> {
        let image = self.game.image();
        // SAFETY: the state step runs from the features' tick, inside the framework's script
        // scope on the game's main thread.
        let address = unsafe { romevi_game::hooks::entity_address(image, car) }?;
        image.u32(address + pools::field::HANDLE)
    }

    /// The copy's pool handle and the component table, to find its plate by.
    fn plate_place(&self, car: u128) -> Option<(u32, u64)> {
        let (_, _, components) = pools::places(self.game.image().base);
        Some((self.pool_handle(car)?, components))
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

    fn fireproof(&mut self, car: u128, on: bool) {
        let vehicle = self.car(car);
        self.game.run(
            native!("SET_DISABLE_VEHICLE_ENGINE_FIRES"),
            &[vehicle.clone(), json!(on)],
        );
        self.game.run(
            native!("SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE"),
            &[vehicle, json!(on)],
        );
    }

    fn freeze(&mut self, car: u128, on: bool) {
        self.game.run(
            native!("FREEZE_ENTITY_POSITION"),
            &[self.car(car), json!(on)],
        );
    }

    fn handle(&mut self, car: u128, handling: Handling) {
        const PERCENT: f32 = 100.0;
        // The power is written whole, so the grip goes after it.
        self.game.run(
            native!("SET_VEHICLE_CHEAT_POWER_INCREASE"),
            &[self.car(car), json!(f32::from(handling.power) / PERCENT)],
        );
        self.game.run(
            native!("MODIFY_VEHICLE_TOP_SPEED"),
            &[self.car(car), json!(f32::from(handling.top_speed))],
        );
        let image = self.game.image();
        if handling.grip != 0 && tyre_grip::supported(image) {
            // SAFETY: the state step runs from the features' tick, inside the framework's script
            // scope on the game's main thread; the code was checked just above, and the power was
            // written a line ago.
            unsafe { tyre_grip::set(image, car, f32::from(handling.grip) / PERCENT) };
        }
    }

    fn invincible(&mut self, car: u128, on: bool, hurt_here: bool) {
        self.game.run(
            native!("SET_ENTITY_INVINCIBLE"),
            &[self.car(car), json!(on || !hurt_here)],
        );
        self.game.run(
            native!("SET_VEHICLE_TYRES_CAN_BURST"),
            &[self.car(car), json!(!on)],
        );
    }

    fn dirt(&mut self, car: u128) -> Option<f32> {
        self.game
            .float(native!("GET_VEHICLE_DIRT_LEVEL"), &[self.car(car)])
    }

    fn set_dirt(&mut self, car: u128, level: f32) {
        self.game.run(
            native!("SET_VEHICLE_DIRT_LEVEL"),
            &[self.car(car), json!(level)],
        );
    }

    fn tank(&mut self, car: u128) -> Option<TankReading> {
        let handle = self.pool_handle(car)?;
        // SAFETY: the state step runs from the features' tick, on the game's main thread; the
        // handle was just read from the copy, which exists.
        let tank = unsafe { romevi_game::fuel::tank(self.game.image(), handle) }?;
        Some(TankReading {
            level: tank.fraction(),
            // A whole number; past what the type holds it is the most there is.
            litres: tank.capacity.round() as u16,
        })
    }

    fn set_fuel(&mut self, car: u128, level: f32) {
        super::tank::fill(self.game, car, level);
    }

    fn plates_supported(&mut self) -> bool {
        let held = number_plate::supported(self.game.image());
        if !held {
            tracing::warn!(
                "plates: this game build does not have the plate's layout this framework reads; vehicles' plates are left to each game"
            );
        }
        held
    }

    fn plate(&mut self, car: u128) -> Option<Reading> {
        let image = self.game.image();
        let (handle, components) = self.plate_place(car)?;
        Some(Reading {
            text: number_plate::read(image, components, handle)?,
            rebuilding: number_plate::rebuilding(image, components, handle)?,
        })
    }

    fn write_plate(&mut self, car: u128, text: [u8; MAX_PLATE]) -> bool {
        let Some((handle, components)) = self.plate_place(car) else {
            return false;
        };
        // SAFETY: `States::step` writes only after `plates_supported` held, from the features'
        // tick inside the framework's script scope on the game's main thread.
        unsafe { number_plate::write(self.game.image(), components, handle, text) }
    }

    fn wash(&mut self, car: u128) {
        self.game.run(
            native!("WASH_DECALS_FROM_VEHICLE"),
            &[self.car(car), json!(WASH_ALL)],
        );
    }
}

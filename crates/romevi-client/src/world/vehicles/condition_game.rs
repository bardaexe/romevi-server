// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' broken parts in the frame (`super::condition`), and the game's natives behind
//! its [`BodyShop`]. What the natives do: `docs/design/NATIVES-TRACED.md`, "Vehicle parts".

use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::condition::{DOORS, VehicleCondition, WHEELS, WINDOWS};
use romevi_session::entity::{self, FULL_HEALTH, status};
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::motion::distance;
use crate::game::{Game, entity as handle, native};

use super::condition::{BodyShop, Car};
use super::condition_service::{open, serviced};
use super::copies::{Vehicles, guid};
use super::tick::vehicles_of;

/// The damage a tyre is burst with: a wheel's full health (the float at `+0x6159C28`, game build
/// 1.0.2.1).
const TYRE_BURST_DAMAGE: f32 = 1000.0;
/// `IS_VEHICLE_TYRE_BURST`'s `completely`: false asks for a wheel below full health, true for one
/// at 0. Which a bullet leaves is still to be seen in the game.
const BURST_COMPLETELY: bool = false;
/// `SET_VEHICLE_TYRE_BURST`'s `onRim`: the tyre is flat, not gone from its rim.
const ON_RIM: bool = false;
/// `SET_VEHICLE_DOOR_BROKEN`'s `deleteDoor`: the door goes, as each game would drop it somewhere
/// else.
const DOOR_DELETED: bool = true;

/// Once a frame, after the state step: each copy's parts as the server has them, and what broke
/// on the cars this game simulates queued for the server.
pub(super) fn conditions(
    game: &Game,
    vehicles: &mut Vehicles,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
    now: Instant,
) {
    let inside = reading
        .and_then(|reading| reading.vehicle.as_ref())
        .and_then(guid);
    // The game's own Repair at a gas station: only while a station's thread runs.
    let service = open(
        crate::platform::features::current().as_ref(),
        romevi_game::gas_probe::station_runs(),
    );
    let me_at = reading.map(|reading| reading.position).filter(|_| service);
    let cars: Vec<Car> = vehicles_of(entities)
        .filter_map(|shared| {
            let copy = vehicles.copies.get(&shared.id)?;
            let guid = copy.body.live()?;
            let detail = shared.detail.vehicle_detail();
            let simulating = me.is_some() && shared.simulator == me;
            let driven = inside == Some(guid);
            let apart = me_at.and_then(|at| away(game, guid, at));
            Some(Car {
                id: shared.id,
                guid,
                model: shared.model,
                view: detail.condition,
                simulating,
                protected: !simulating || detail.invincible,
                driven,
                wrecked: copy.wrecked || shared.body.flags & status::DESTROYED != 0,
                bones: bones(game, guid),
                doors: copy.doors.known(guid).unwrap_or(0),
                serviced: serviced(service, driven, apart),
            })
        })
        .collect();
    let mut shop = GameShop { game };
    let told = vehicles.conditions.step(&mut shop, &cars, now);
    vehicles.outgoing.extend(told);
}

/// How far the copy `car` is from `at`, in metres, when the game says where it is.
fn away(game: &Game, car: u128, at: [f32; 3]) -> Option<f32> {
    let position = game.vector(native!("GET_ENTITY_COORDS"), &[handle(car), json!(true)])?;
    Some(distance(position, at))
}

/// Whether the copy `car` may have its parts read and broken: not when its model's bone table
/// reads as missing (what cannot be read is left to the game, as before).
fn bones(game: &Game, car: u128) -> bool {
    // SAFETY: the conditions step runs from the features' tick, inside the framework's script
    // scope on the game's main thread.
    (unsafe { crate::game::natives::vehicle_bones(game.image(), car) }) != Some(false)
}

struct GameShop<'g, 'a> {
    game: &'g Game<'a>,
}

/// A native's yes or no; none when it gave neither.
fn answer(results: Option<Vec<Value>>) -> Option<bool> {
    results?.first()?.as_bool()
}

impl GameShop<'_, '_> {
    /// Break `parts` of `vehicle`; a tyre that is burst already is left as it is.
    fn break_each(&mut self, car: u128, vehicle: &Value, parts: &VehicleCondition) {
        for door in (0..DOORS).filter(|n| parts.doors_off & (1 << n) != 0) {
            self.game.run(
                native!("SET_VEHICLE_DOOR_BROKEN"),
                &[vehicle.clone(), json!(door), json!(DOOR_DELETED)],
            );
        }
        for wheel in (0..WHEELS).filter(|n| parts.tyres_burst & (1 << n) != 0) {
            if self.tyre_burst(car, wheel) == Some(true) {
                continue;
            }
            self.game.run(
                native!("SET_VEHICLE_TYRE_BURST"),
                &[
                    vehicle.clone(),
                    json!(wheel),
                    json!(ON_RIM),
                    json!(TYRE_BURST_DAMAGE),
                ],
            );
        }
        for window in (0..WINDOWS).filter(|n| parts.windows_gone & (1 << n) != 0) {
            self.game.run(
                native!("REMOVE_VEHICLE_WINDOW"),
                &[vehicle.clone(), json!(window)],
            );
        }
    }

    fn invincible(&self, vehicle: &Value, on: bool) {
        self.game.run(
            native!("SET_ENTITY_INVINCIBLE"),
            &[vehicle.clone(), json!(on)],
        );
    }
}

impl BodyShop for GameShop<'_, '_> {
    fn door_off(&mut self, car: u128, door: u8) -> Option<bool> {
        answer(self.game.call(
            native!("_IS_VEHICLE_DOOR_BROKEN"),
            &[handle(car), json!(door)],
        ))
    }

    fn any_tyre_burst(&mut self, car: u128) -> Option<bool> {
        answer(
            self.game
                .call(native!("_IS_VEHICLE_ANY_TYRE_BURST"), &[handle(car)]),
        )
    }

    fn tyre_burst(&mut self, car: u128, wheel: u8) -> Option<bool> {
        answer(self.game.call(
            native!("IS_VEHICLE_TYRE_BURST"),
            &[handle(car), json!(wheel), json!(BURST_COMPLETELY)],
        ))
    }

    fn every_window_whole(&mut self, car: u128) -> Option<bool> {
        answer(
            self.game
                .call(native!("_ARE_ALL_VEHICLE_WINDOWS_UNBROKEN"), &[handle(car)]),
        )
    }

    fn window_intact(&mut self, car: u128, window: u8) -> Option<bool> {
        answer(self.game.call(
            native!("IS_VEHICLE_WINDOW_INTACT"),
            &[handle(car), json!(window)],
        ))
    }

    fn break_parts(&mut self, car: u128, parts: &VehicleCondition, protected: bool) {
        let vehicle = handle(car);
        // Run as the server's order, so the hooks neither withhold nor claim it.
        romevi_game::hooks::ordered(|| {
            if protected {
                self.invincible(&vehicle, false);
            }
            self.break_each(car, &vehicle, parts);
            if protected {
                self.invincible(&vehicle, true);
            }
        });
    }

    fn repair(&mut self, car: u128) {
        let vehicle = handle(car);
        self.game
            .run(native!("SET_VEHICLE_FIXED"), std::slice::from_ref(&vehicle));
        // The server holds both full after a repair; the simulating game's reports say them.
        self.game.run(
            native!("SET_VEHICLE_ENGINE_HEALTH"),
            &[vehicle.clone(), json!(FULL_HEALTH)],
        );
        self.game.run(
            native!("SET_VEHICLE_BODY_HEALTH"),
            &[vehicle, json!(FULL_HEALTH)],
        );
    }

    fn health(&mut self, car: u128) -> Option<(f32, f32)> {
        let vehicle = handle(car);
        let engine = self.game.float(
            native!("GET_VEHICLE_ENGINE_HEALTH"),
            std::slice::from_ref(&vehicle),
        )?;
        let body = self.game.float(
            native!("GET_VEHICLE_BODY_HEALTH"),
            std::slice::from_ref(&vehicle),
        )?;
        Some((engine, body))
    }
}

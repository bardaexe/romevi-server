// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The car alarms' step in the frame (`super::alarm`), and the game's natives behind its
//! [`Siren`].

use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{self, status};
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, native};

use super::alarm::{Car, Siren};
use super::copies::Vehicles;
use super::tick::vehicles_of;

/// Once a frame, after the vehicles' state: each copy's alarm as the views say, and what to tell
/// the server queued. Copies let go of that this game made sound are quieted.
pub(super) fn alarms(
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
                on: shared.detail.vehicle_detail().alarm,
                simulating: me.is_some() && shared.simulator == me,
                wrecked: shared.body.flags & status::DESTROYED != 0,
            })
        })
        .collect();
    let mut siren = GameSiren { game };
    let (told, quiet) = vehicles.alarms.step(&mut siren, &cars, now);
    for guid in quiet.into_iter().filter(|guid| game.valid(*guid)) {
        siren.stop(guid);
    }
    vehicles.outgoing.extend(told);
}

struct GameSiren<'g, 'a> {
    game: &'g Game<'a>,
}

impl GameSiren<'_, '_> {
    fn car(&self, car: u128) -> Value {
        handle(car)
    }
}

impl Siren for GameSiren<'_, '_> {
    fn sounding(&mut self, car: u128) -> bool {
        self.game
            .bool(native!("IS_VEHICLE_ALARM_ACTIVATED"), &[self.car(car)])
    }

    fn start(&mut self, car: u128) {
        self.game
            .run(native!("START_VEHICLE_ALARM"), &[self.car(car)]);
    }

    fn stop(&mut self, car: u128) {
        // The first ends the alarm that sounds; the second disarms the car, which the start armed.
        for native in [native!("_STOP_VEHICLE_ALARM"), native!("SET_VEHICLE_ALARM")] {
            self.game.run(native, &[self.car(car), json!(false)]);
        }
    }
}

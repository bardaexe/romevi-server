// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The car alarms' step in the frame (`super::alarm`), and the game's natives behind its
//! [`Siren`]. The alarm's three natives are named from their hashes (inferred, not traced): what
//! they do needs checking in the game.

use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{self, status};
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, native};

use super::alarm::{Car, MEANS, Means, PULSE_ON, Siren};
use super::copies::Vehicles;
use super::lights;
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
    let (told, quiet) = vehicles.alarms.step(MEANS, &mut siren, &cars, now);
    for guid in quiet.into_iter().filter(|guid| game.valid(*guid)) {
        match MEANS {
            Means::GameAlarm => siren.stop(guid),
            Means::HornAndHazards => siren.pulse(guid, false),
        }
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
        self.game
            .run(native!("SET_VEHICLE_ALARM"), &[self.car(car), json!(false)]);
    }

    fn pulse(&mut self, car: u128, on: bool) {
        let vehicle = self.car(car);
        lights::set_channel(self.game, &vehicle, lights::HAZARD, on);
        if on {
            let length = i32::try_from(PULSE_ON.as_millis()).unwrap_or(i32::MAX);
            self.game.run(
                native!("_PLAY_VEHICLE_HORN_FOR_DURATION"),
                &[vehicle, json!(length)],
            );
        } else {
            self.game.run(
                native!("_STOP_VEHICLE_HORN"),
                std::slice::from_ref(&vehicle),
            );
        }
    }
}

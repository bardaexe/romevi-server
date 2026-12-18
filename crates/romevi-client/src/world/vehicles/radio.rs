// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Car radios, this game's side (protocol 20, `romevi_session::radio`). Each shared vehicle's
//! view carries the station the server decided for it. This game tunes every copy to it, so the
//! passengers and the players around hear what the driver hears. At the wheel, the player tunes
//! the car's radio with the game's own controls: what the game plays is read back and said
//! (`vehicle.radio`), unless the server's word is new (a resource tuned the car). A car tuned to
//! the server's own station has the game's radio off, and its stream plays in the server's
//! station page (`crate::pages::radio`), louder the nearer the car.

use std::time::{Duration, Instant};

use romevi_session::entity::{self, EntityId};
use romevi_session::packet::ToServer;
use romevi_session::{DRIVER, PlayerId, radio};
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::native;
use crate::game::{Game, entity as handle};

use super::copies::{Vehicles, guid};
use super::tick::vehicles_of;

/// How often the radios are looked at: a station change is no frame's matter.
pub(super) const CHECK_EVERY: Duration = Duration::from_millis(250);
/// After this game tuned a car, its game takes a moment to change station: what it plays is not
/// read back for this long.
pub(super) const SETTLE: Duration = Duration::from_secs(1);
/// A station said and not yet in the views is said again after this.
pub(super) const REPORT_AGAIN: Duration = Duration::from_secs(2);

/// What this game did with one car's radio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tuning {
    /// The station the views last carried.
    seen: u32,
    /// The station this game last tuned the car to or said, and when it tuned it.
    applied: Option<u32>,
    tuned_at: Option<Instant>,
    /// What the driver's game last said, and when.
    reported: Option<(u32, Instant)>,
}

/// What to do with a car's radio now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Keep,
    /// Tune this game's copy to the station.
    Tune(u32),
    /// Say the station the driver tuned (`vehicle.radio`).
    Report(u32),
}

impl Tuning {
    /// One look at the car: `view` is the station the views carry, `driving` what the game
    /// plays in it when the local player is at its wheel (none otherwise).
    pub(super) fn step(&mut self, view: u32, driving: Option<u32>, now: Instant) -> Step {
        let changed = view != self.seen;
        self.seen = view;
        let Some(playing) = driving else {
            // Someone else's car: it plays what the views say, once they say anything.
            return if view != radio::UNKNOWN && self.applied != Some(view) {
                self.tune(view, now)
            } else {
                Step::Keep
            };
        };
        // The server's new word that is not what this game said: a resource tuned it.
        let ours = self.reported.is_some_and(|(station, _)| station == view);
        if changed && view != radio::UNKNOWN && !ours && self.applied != Some(view) {
            return self.tune(view, now);
        }
        let settling = self
            .tuned_at
            .is_some_and(|at| now.saturating_duration_since(at) < SETTLE);
        if settling || !radio::reportable(playing) || expected(view) == Some(playing) {
            return Step::Keep;
        }
        let said = self.reported.is_some_and(|(station, at)| {
            station == playing && now.saturating_duration_since(at) < REPORT_AGAIN
        });
        if said {
            return Step::Keep;
        }
        self.reported = Some((playing, now));
        self.applied = Some(playing);
        Step::Report(playing)
    }

    fn tune(&mut self, station: u32, now: Instant) -> Step {
        self.applied = Some(station);
        self.tuned_at = Some(now);
        Step::Tune(station)
    }
}

/// What the game plays in a car the views have at `view`: the server's station has the game's
/// radio off; nothing known is whatever it plays.
fn expected(view: u32) -> Option<u32> {
    match view {
        radio::UNKNOWN => None,
        radio::SERVER => Some(radio::OFF),
        station => Some(station),
    }
}

/// Every [`CHECK_EVERY`]: each copy's radio tuned or read back, and the loudness of the server's
/// station here (`crate::pages::radio`): the nearest car playing it, and whether the player sits
/// in it.
pub(super) fn radios(
    game: &Game,
    vehicles: &mut Vehicles,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
    now: Instant,
) {
    let due = vehicles
        .radio_checked
        .is_none_or(|at| now.saturating_duration_since(at) >= CHECK_EVERY);
    if !due {
        return;
    }
    vehicles.radio_checked = Some(now);
    let copies = &vehicles.copies;
    vehicles.radios.retain(|id, _| copies.contains_key(id));
    let inside = reading
        .and_then(|reading| reading.vehicle.as_ref())
        .and_then(guid);
    let mut nearest: Option<(f32, bool)> = None;
    for shared in vehicles_of(entities) {
        let Some(live) = vehicles
            .copies
            .get(&shared.id)
            .and_then(|copy| copy.body.live())
        else {
            continue;
        };
        let vehicle = handle(live);
        let view = shared.detail.radio();
        let driving = me
            .filter(|me| shared.seats.contains(&(DRIVER, *me)))
            .and_then(|_| playing(game, &vehicle));
        let tuning = vehicles.radios.entry(shared.id).or_default();
        match tuning.step(view, driving, now) {
            Step::Keep => {}
            Step::Tune(station) => tune(game, &vehicle, shared.id, station),
            Step::Report(station) => {
                tracing::info!(
                    "car radio: the driver tuned shared vehicle {} to {station:#010x}",
                    shared.id.get()
                );
                vehicles.outgoing.push(ToServer::Radio {
                    entity: shared.id.get(),
                    station,
                });
            }
        }
        if view == radio::SERVER {
            let sitting = inside == Some(live);
            let distance = reading.map_or(f32::MAX, |reading| {
                distance(reading.position, shared.body.position)
            });
            let distance = if sitting { 0.0 } else { distance };
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, sitting));
            }
        }
    }
    crate::platform::radio::set_nearest(nearest);
}

/// The distance between two places, in metres.
fn distance(from: [f32; 3], to: [f32; 3]) -> f32 {
    let [x, y, z] = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    (x * x + y * y + z * z).sqrt()
}

/// What the game plays in the car the local player drives: off, or a station's hash. None when
/// the game does not say.
fn playing(game: &Game, vehicle: &Value) -> Option<u32> {
    let on = game.bool(
        native!("_GET_ENTITY_RADIO_IS_ON"),
        &[vehicle.clone(), json!(false)],
    );
    if !on {
        return Some(radio::OFF);
    }
    let station = game.int(
        native!("_GET_ENTITY_RADIO_STATION"),
        std::slice::from_ref(vehicle),
    )?;
    // The game's int is the hash's 32 bits.
    Some(station as u32).filter(|station| *station != radio::UNKNOWN)
}

/// Tune this game's copy of shared vehicle `id` to `station`: off for off and for the server's
/// own station (whose stream the page plays).
fn tune(game: &Game, vehicle: &Value, id: EntityId, station: u32) {
    let done = match station {
        radio::OFF | radio::SERVER => game.run(
            native!("_TURN_ENTITY_RADIO_OFF"),
            &[vehicle.clone(), json!(false)],
        ),
        station => {
            game.run(
                native!("_TURN_ENTITY_RADIO_ON"),
                &[vehicle.clone(), json!(false)],
            ) && game.run(
                native!("_CHANGE_ENTITY_RADIO_STATION"),
                // The game takes the hash's 32 bits as its int.
                &[
                    vehicle.clone(),
                    json!(station as i32),
                    json!(false),
                    json!(false),
                ],
            )
        }
    };
    tracing::info!(
        "car radio: shared vehicle {} tuned to {station:#010x} here{}",
        id.get(),
        if done { "" } else { " (the game refused)" }
    );
}

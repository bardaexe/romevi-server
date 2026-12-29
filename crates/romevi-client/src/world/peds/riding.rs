// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy this game simulates that rides with a player (`Task::Ride`): on foot it follows them
//! (its task, `tasks::start`); when they sit in a shared vehicle, this game asks the server for
//! a free passenger seat there (`ped.ride`), and the ped gets into the seat the server gives;
//! when the server takes the seat back (the player got out), the ped gets out and follows again.

use std::time::{Duration, Instant};

use romevi_session::entity::{self, EntityId, Task};
use romevi_session::packet::ToServer;
use romevi_session::{MAX_SEAT, PlayerId};
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, entity as handle, motion};
use crate::world::registry;

use super::tasks::{ENTER_TIMEOUT, enter};

/// A seat is asked for again after this, while the server gives none.
const ASK_EVERY: Duration = Duration::from_secs(1);

/// What a riding copy did between frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Riding {
    /// The vehicle a seat was last asked for in, and when.
    asked: Option<(EntityId, Instant)>,
    /// The seat it was last sent into, and when.
    boarding: Option<(EntityId, i8, Instant)>,
    /// It was sent out of a vehicle the server no longer seats it in.
    leaving: bool,
}

impl Riding {
    /// Somebody else takes the copy's place: on foot (not `sitting` in a vehicle) they are sent to their
    /// seat again.
    pub(super) fn taken_over(&mut self, sitting: bool) {
        if !sitting {
            self.boarding = None;
        }
    }
}

/// One frame of riding copy `id` (`ped`), whose task is `task`, among the shared `entities`.
/// Whether its task must start again: it is out of a vehicle it left, and follows on foot.
pub(super) fn step(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    riding: &mut Riding,
    entities: &[entity::Shared],
    (id, ped): (EntityId, &Value),
    task: &Task,
) -> bool {
    let Task::Ride { player } = task else {
        *riding = Riding::default();
        return false;
    };
    match entity::Shared::seat_of_ped(entities, id) {
        Some(seat) => {
            board(game, riding, ped, seat);
            false
        }
        None => {
            riding.boarding = None;
            if in_a_vehicle(game, ped) {
                get_out(game, riding, ped);
                return false;
            }
            let restart = std::mem::take(&mut riding.leaving);
            if let Some(vehicle) = vehicle_of(entities, PlayerId::new(*player)) {
                ask(game, outgoing, riding, id, vehicle);
            }
            restart
        }
    }
}

/// Into the seat the server gave: sent once a seat, and put there when it has not got in by
/// [`ENTER_TIMEOUT`] (every other game shows it seated already), or once it is up when the game
/// has it limp then.
fn board(game: &Game, riding: &mut Riding, ped: &Value, (vehicle, seat): (EntityId, i8)) {
    riding.leaving = false;
    let now = Instant::now();
    let sent = riding
        .boarding
        .filter(|(car, place, _)| (*car, *place) == (vehicle, seat));
    let late = sent.is_some_and(|(_, _, when)| when.elapsed() >= ENTER_TIMEOUT);
    if sent.is_some() && !(late && !in_a_vehicle(game, ped)) {
        return;
    }
    let Some(car) = registry::vehicle(vehicle) else {
        return;
    };
    // Limp in the game: put in its seat once it is up.
    if late && motion::limp(game, ped) {
        return;
    }
    riding.boarding = Some((vehicle, seat, now));
    if late {
        game.run(
            native!("SET_PED_INTO_VEHICLE"),
            &[ped.clone(), handle(car), json!(seat)],
        );
    } else {
        enter(game, ped.clone(), car, seat);
    }
}

/// Out of the vehicle it is in, once.
fn get_out(game: &Game, riding: &mut Riding, ped: &Value) {
    if riding.leaving {
        return;
    }
    riding.leaving = true;
    if let Some(car) = game.entity(
        native!("GET_VEHICLE_PED_IS_USING"),
        &[ped.clone(), json!(false)],
    ) {
        game.run(
            native!("TASK_LEAVE_VEHICLE"),
            &[ped.clone(), car, json!(0), json!(0), json!(0), json!(0)],
        );
    }
}

/// The server is asked for a free passenger seat of `vehicle`, at most every [`ASK_EVERY`].
fn ask(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    riding: &mut Riding,
    id: EntityId,
    vehicle: &entity::Shared,
) {
    let now = Instant::now();
    let recent = riding.asked.is_some_and(|(asked, when)| {
        asked == vehicle.id && now.saturating_duration_since(when) < ASK_EVERY
    });
    if recent {
        return;
    }
    let Some(seat) = registry::vehicle(vehicle.id).and_then(|car| free_seat(game, car, vehicle))
    else {
        return;
    };
    riding.asked = Some((vehicle.id, now));
    outgoing.push(ToServer::RideSeat {
        entity: id.get(),
        vehicle: vehicle.id.get(),
        seat,
    });
}

/// The first passenger seat of `car` (shared vehicle `shared`) that the server gives nobody and
/// the game shows free.
fn free_seat(game: &Game, car: u128, shared: &entity::Shared) -> Option<i8> {
    let passengers = game.int(
        native!("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS"),
        &[handle(car)],
    )?;
    (0..passengers.clamp(0, i64::from(MAX_SEAT) + 1))
        .map(|seat| seat as i8)
        .find(|seat| {
            !shared.seats.iter().any(|(taken, _)| taken == seat)
                && game.bool(native!("IS_VEHICLE_SEAT_FREE"), &[handle(car), json!(seat)])
        })
}

/// The shared vehicle `player` sits in among `entities`, if any.
fn vehicle_of(entities: &[entity::Shared], player: PlayerId) -> Option<&entity::Shared> {
    entities
        .iter()
        .find(|shared| shared.kind == entity::Kind::Vehicle && shared.seat_of(player).is_some())
}

/// Whether `ped` is in a vehicle, getting in or out included.
pub(super) fn in_a_vehicle(game: &Game, ped: &Value) -> bool {
    game.bool(
        native!("IS_PED_IN_ANY_VEHICLE"),
        &[ped.clone(), json!(false), json!(false), json!(false)],
    )
}

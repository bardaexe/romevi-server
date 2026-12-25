// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Getting in beside another player. The game's own enter (its enter button) heads for the
//! driver's seat, and at a car another player drives that means pulling their stand-in out: at a
//! car the stand-in is dragged out on this screen, at a helicopter the pilot glitches. The server
//! would refuse that seat anyway. So when the game's enter goes for a seat another player holds,
//! its task is ended at once and the server is asked for a free passenger seat instead; granted,
//! the player is put in it.

use std::time::{Duration, Instant};

use romevi_session::entity::{self, ENTITY_BASE, EntityId};
use romevi_session::packet::ToServer;
use romevi_session::{MAX_SEAT, PlayerId};
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, entity as handle};
use crate::platform::telemetry::decision;

use super::body::record;
use super::copies::Vehicles;
use super::seat::ASK_AGAIN;

/// A passenger seat asked for in place of another player's is put in only when the server
/// grants it within this; later the player may have walked on.
pub(super) const BOARD_WITHIN: Duration = Duration::from_secs(3);

/// A seat a resource puts the player in waits this long for its vehicle to be in this game: as
/// long as the server holds the seat for a player its game does not show in it yet.
pub(super) const PLACE_WITHIN: Duration = Duration::from_secs(5);

/// The seat waiting in `placing` whose vehicle is in this game now (`live`: its copy), to be
/// taken; one that waited too long is given up.
pub(super) fn place_due(
    placing: &mut Option<(EntityId, i8, Instant)>,
    live: impl Fn(EntityId) -> Option<u128>,
    now: Instant,
) -> Option<(EntityId, u128, i8)> {
    let (id, seat, since) = (*placing)?;
    let copy = live(id);
    if copy.is_some() || now.saturating_duration_since(since) >= PLACE_WITHIN {
        *placing = None;
    }
    copy.map(|copy| (id, copy, seat))
}

/// Put the player (`ped`) in the seat a resource chose, once its vehicle is there: the order for a
/// car just made comes before the car.
pub(super) fn place(game: &Game, vehicles: &mut Vehicles, ped: &Value, now: Instant) {
    let copies = &vehicles.copies;
    let live = |id| {
        copies
            .get(&id)
            .and_then(|copy: &super::copies::Copy| copy.body.live())
    };
    if let Some((id, copy, seat)) = place_due(&mut vehicles.placing, live, now) {
        game.run(
            native!("SET_PED_INTO_VEHICLE"),
            &[ped.clone(), handle(copy), json!(seat)],
        );
        record(decision::SEAT_ORDERED, id, f32::from(seat), 0);
    }
}

/// Whether `seat`, of a vehicle seated as `seats`, is held by a player other than `me`. A ped
/// holds a seat by its entity id (from [`ENTITY_BASE`]): it is not a player.
pub(super) fn held_by_other_player(seats: &[(i8, PlayerId)], seat: i8, me: PlayerId) -> bool {
    seats.iter().any(|(held, holder)| {
        *held == seat && *holder != me && holder.get() < u64::from(ENTITY_BASE)
    })
}

/// The first of a vehicle's `passengers` passenger seats (0 and up) that nobody in `seats`
/// holds.
pub(super) fn free_passenger_seat(seats: &[(i8, PlayerId)], passengers: i8) -> Option<i8> {
    (0..passengers.min(MAX_SEAT.saturating_add(1)))
        .find(|seat| !seats.iter().any(|(held, _)| held == seat))
}

/// The local player (`ped`, server id `me`) getting into `seat` of `shared` (this game's copy
/// `car`). When another player holds that seat, the game's enter task is ended and a free
/// passenger seat is asked for instead (none free: the player only stops). False: the seat is
/// not another player's, and the game's enter goes on.
pub(super) fn instead(
    game: &Game,
    vehicles: &mut Vehicles,
    (ped, me): (&Value, PlayerId),
    (shared, car, seat): (&entity::Shared, u128, i8),
    now: Instant,
) -> bool {
    if !held_by_other_player(&shared.seats, seat, me) {
        return false;
    }
    game.run(
        native!("CLEAR_PED_TASKS"),
        &[ped.clone(), json!(false), json!(false)],
    );
    let passengers = game
        .int(
            native!("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS"),
            &[handle(car)],
        )
        .and_then(|passengers| i8::try_from(passengers).ok())
        .unwrap_or(0);
    if let Some(free) = free_passenger_seat(&shared.seats, passengers) {
        ask(vehicles, shared.id, free, now);
    }
    true
}

/// Ask the server for `seat` of `id` in place of another player's seat, unless it was just
/// asked.
fn ask(vehicles: &mut Vehicles, id: EntityId, seat: i8, now: Instant) {
    let asked_now = vehicles.asked.is_some_and(|(asked, at, when)| {
        (asked, at) == (id, seat) && now.saturating_duration_since(when) < ASK_AGAIN
    });
    if !asked_now {
        vehicles.outgoing.push(ToServer::Seat {
            entity: id.get(),
            seat,
        });
        vehicles.asked = Some((id, seat, now));
    }
    vehicles.boarding = Some((id, seat, now));
}

/// The server answered `seat` of `entity`: a seat asked for in place of another player's, granted
/// within [`BOARD_WITHIN`], is the one the player is put in (`ped`).
pub(super) fn answered(
    game: &Game,
    vehicles: &mut Vehicles,
    ped: Option<&Value>,
    (entity, seat, granted): (EntityId, i8, bool),
    now: Instant,
) {
    let Some((asked, at, when)) = vehicles.boarding else {
        return;
    };
    if (asked, at) != (entity, seat) {
        return;
    }
    vehicles.boarding = None;
    let fresh = now.saturating_duration_since(when) < BOARD_WITHIN;
    let copy = vehicles
        .copies
        .get(&entity)
        .and_then(|copy| copy.body.live());
    if let (true, true, Some(ped), Some(copy)) = (granted, fresh, ped, copy) {
        game.run(
            native!("SET_PED_INTO_VEHICLE"),
            &[ped.clone(), handle(copy), json!(seat)],
        );
    }
}

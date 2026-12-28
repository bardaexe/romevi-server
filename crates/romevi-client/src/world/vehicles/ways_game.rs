// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The other players in a copy of a shared vehicle: their stand-ins seated in it, or sent on the
//! game's own way into the seat or out of it while their players are ([`super::ways`]),
//! with the developer switch [`settings::seat_ways`] until that was seen in the game.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::entity;
use romevi_session::{PlayerId, Transform};
use serde_json::{Value, json};

use crate::game::native;
use crate::game::{Game, entity as handle};
use crate::platform::settings;
use crate::world::registry;

use super::ways::{ENTER_FOR, ENTER_NEAR, Look, STANDS_BELOW, Step, Ways};

/// `TASK_ENTER_VEHICLE`'s `speed` for a stand-in's way in: what the shared peds' own enter task
/// gives (`world/peds`).
const ENTER_SPEED: f32 = 1.0;
/// `TASK_ENTER_VEHICLE`'s `flag` for a stand-in's way in: what the shared peds' own enter task
/// gives (`world/peds`).
const ENTER_FLAG: i32 = 1;
/// `TASK_LEAVE_VEHICLE`'s `flags` for a stand-in's way out: none, the game's own way out (as a
/// resource's order out without `jump`, `super::orders::leave_flags`).
const LEAVE_PLAIN: i32 = 0;

/// What one copy's riders are seated against this frame: where each sat last frame, the riders
/// listed so far, the ways kept and the other players' poses.
pub(super) struct Riding<'a> {
    pub(super) seated: &'a BTreeMap<PlayerId, (u128, i8)>,
    pub(super) riders: &'a mut BTreeMap<PlayerId, (u128, i8)>,
    pub(super) ways: &'a mut Ways,
    pub(super) others: &'a [(PlayerId, Transform)],
    pub(super) now: Instant,
}

/// The other players in it: their stand-ins seated in the copy `guid` (`vehicle` as natives take
/// it), or on their way into or out of the seat, and listed in `riding.riders`.
pub(super) fn seat_riders(
    game: &Game,
    riding: &mut Riding,
    me: Option<PlayerId>,
    shared: &entity::Shared,
    (guid, vehicle): (u128, &Value),
) {
    for (seat, player) in &shared.seats {
        if Some(*player) == me {
            continue;
        }
        let Some(stand_in) = registry::stand_in(*player) else {
            continue;
        };
        let flags = riding
            .others
            .iter()
            .find(|(id, _)| id == player)
            .filter(|_| settings::seat_ways())
            .map_or(0, |(_, pose)| pose.action().flags);
        let mut look = Looked {
            game,
            stand_in: handle(stand_in),
            stand_in_guid: stand_in,
            vehicle,
            seat: *seat,
        };
        let step = riding
            .ways
            .step(*player, (guid, *seat), flags, &mut look, riding.now);
        let moved = riding.seated.get(player) != Some(&(guid, *seat));
        match step {
            Step::Plain if moved => put(game, &look.stand_in, vehicle, *seat),
            Step::Seat => put(game, &look.stand_in, vehicle, *seat),
            Step::Enter => enter(game, &look.stand_in, vehicle, *seat),
            Step::Leave => leave(game, &look.stand_in, vehicle),
            Step::Plain | Step::Wait => {}
        }
        riding.riders.insert(*player, (guid, *seat));
    }
}

/// The ways of players no longer seated in any copy are forgotten.
pub(super) fn forget_ways(ways: &mut Ways, riders: &BTreeMap<PlayerId, (u128, i8)>) {
    let seated: BTreeSet<PlayerId> = riders.keys().copied().collect();
    ways.keep_only(&seated);
}

/// The stand-in put in its seat at once.
fn put(game: &Game, stand_in: &Value, vehicle: &Value, seat: i8) {
    game.run(
        native!("SET_PED_INTO_VEHICLE"),
        &[stand_in.clone(), vehicle.clone(), json!(seat)],
    );
}

/// The stand-in sent on the game's own way into its seat.
fn enter(game: &Game, stand_in: &Value, vehicle: &Value, seat: i8) {
    game.run(
        native!("TASK_ENTER_VEHICLE"),
        &[
            stand_in.clone(),
            vehicle.clone(),
            json!(ENTER_FOR.as_millis() as i64),
            json!(seat),
            json!(ENTER_SPEED),
            json!(ENTER_FLAG),
        ],
    );
}

/// The stand-in sent on the game's own way out of the copy.
fn leave(game: &Game, stand_in: &Value, vehicle: &Value) {
    game.run(
        native!("TASK_LEAVE_VEHICLE"),
        &[
            stand_in.clone(),
            vehicle.clone(),
            json!(LEAVE_PLAIN),
            json!(0),
            json!(0),
            json!(0),
        ],
    );
}

/// The game's word on a stand-in and the copy it rides, read when a way asks.
struct Looked<'a> {
    game: &'a Game<'a>,
    stand_in: Value,
    stand_in_guid: u128,
    vehicle: &'a Value,
    seat: i8,
}

impl Look for Looked<'_> {
    fn stands(&mut self) -> bool {
        self.game
            .float(
                native!("GET_ENTITY_SPEED"),
                std::slice::from_ref(self.vehicle),
            )
            .is_some_and(|speed| speed < STANDS_BELOW)
    }

    fn near(&mut self) -> bool {
        let at = |entity: &Value| {
            self.game
                .vector(native!("GET_ENTITY_COORDS"), &[entity.clone(), json!(true)])
        };
        at(&self.stand_in)
            .zip(at(self.vehicle))
            .is_some_and(|(stand_in, vehicle)| {
                crate::game::motion::distance(stand_in, vehicle) <= ENTER_NEAR
            })
    }

    fn seat_free(&mut self) -> bool {
        self.game
            .entity(
                native!("GET_PED_IN_VEHICLE_SEAT"),
                &[self.vehicle.clone(), json!(self.seat)],
            )
            .and_then(|ped| super::copies::guid(&ped))
            .is_none_or(|ped| ped == self.stand_in_guid)
    }

    fn able(&mut self) -> bool {
        !self.game.bool(
            native!("IS_PED_DEAD_OR_DYING"),
            &[self.stand_in.clone(), json!(true)],
        ) && !self.game.bool(
            native!("IS_PED_RAGDOLL"),
            std::slice::from_ref(&self.stand_in),
        )
    }

    fn getting_in(&mut self) -> Option<bool> {
        self.game
            .call(
                native!("IS_PED_GETTING_INTO_A_VEHICLE"),
                std::slice::from_ref(&self.stand_in),
            )
            .and_then(|results| results.first()?.as_bool())
    }

    fn sits(&mut self) -> bool {
        self.game.bool(
            native!("IS_PED_SITTING_IN_VEHICLE"),
            &[self.stand_in.clone(), self.vehicle.clone()],
        )
    }
}

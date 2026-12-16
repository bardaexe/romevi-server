// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The stand-ins' frame: those no longer listed go, each listed player's is made, kept in the
//! game and moved after its player.

use std::time::Instant;

use romevi_session::{DRIVER, PlayerId, Transform, action};
use serde_json::Value;

use super::check::{check, check_due};
use super::follow::follow;
use super::model::{first_model, follow_model};
use super::stand_in::{
    REMAKE_FRAMES, STAND_INS, StandIn, StandIns, die, leave_car, next_making, own, publish, remove,
    restart,
};
use crate::game::census::Population;
use crate::game::making::{Body, Told, first, step};
use crate::game::{Game, entity};
use crate::world::registry;

/// What a frame knows besides the poses, for the stand-ins' check lines: the census taken this
/// frame (if one was), where this player is, how old a player's newest sample is (milliseconds,
/// as the server's clock goes), and the time now.
pub(crate) struct Seen<'a> {
    pub population: Option<&'a Population>,
    pub me: Option<[f32; 3]>,
    pub age: &'a dyn Fn(PlayerId) -> Option<f64>,
    pub now: Instant,
}

/// A live stand-in's ped, by whether its value names a live entity now (`valid`) and did on
/// an earlier frame (`seen_valid`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Presence {
    There,
    /// It was, and is not: something removed it.
    Gone,
    /// Never seen: its value may not be one natives take (the check line says), so it is not
    /// made again (a new one would be the same).
    NeverThere,
}

pub(super) fn presence(seen_valid: bool, valid: bool) -> Presence {
    match (valid, seen_valid) {
        (true, _) => Presence::There,
        (false, true) => Presence::Gone,
        (false, false) => Presence::NeverThere,
    }
}

/// Whether the `made`th making of a stand-in that keeps leaving the game is told: the first
/// few, then each time the count doubles.
pub(super) fn worth_telling(made: u32) -> bool {
    made <= 4 || made.is_power_of_two()
}

/// Once a frame: the stand-ins of `players` (interpolated), and none for anyone else. With
/// `shown` false (not in the server's world) there are none. The registry has the stand-ins
/// afterwards.
pub(crate) fn tick(game: &Game, shown: bool, players: &[(PlayerId, Transform)], seen: &Seen) {
    advance(game, shown, players, seen);
    if let Ok(stand_ins) = STAND_INS.lock() {
        publish(&stand_ins);
    }
}

/// The frame's work of [`tick`].
pub(super) fn advance(game: &Game, shown: bool, players: &[(PlayerId, Transform)], seen: &Seen) {
    let Ok(mut guard) = STAND_INS.lock() else {
        return;
    };
    let StandIns { list, made } = &mut *guard;
    let gone: Vec<PlayerId> = list
        .keys()
        .filter(|id| !shown || !players.iter().any(|(player, _)| player == *id))
        .copied()
        .collect();
    for id in gone {
        if let Some(stand_in) = list.remove(&id) {
            tracing::info!(
                "{}: removed ({})",
                stand_in.name(id),
                if shown {
                    "no longer in the server's view"
                } else {
                    "not in the server's world"
                }
            );
            remove(game, stand_in);
        }
    }
    if !shown {
        return;
    }
    let mut starts = 0;
    // The drivers' copies, for passengers: where each copy should be.
    let copies: Vec<(u128, [f32; 3])> = players
        .iter()
        .filter_map(|(id, pose)| {
            let ride = pose.ride().filter(|ride| ride.seat == DRIVER)?;
            let (_, car) = list.get(id)?.car.as_ref()?;
            Some((car.live()?, ride.position))
        })
        .collect();
    for (id, pose) in players {
        let stand_in = match list.entry(*id) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(StandIn::new(next_making(made, *id)))
            }
        };
        stand_in.place = pose.position();
        // Its model: its player's, once a sample names it (the first pose is usually the
        // server's spawn pose, which names none).
        if stand_in.model == 0 {
            match first_model(pose.model(), stand_in.waited) {
                Some(model) => {
                    stand_in.model = model;
                    stand_in.ped = Body::Loading { model, frames: 0 };
                }
                None => {
                    stand_in.waited += 1;
                    continue;
                }
            }
        }
        let heading = pose.heading().to_degrees();
        if matches!(stand_in.ped, Body::Resting(0)) {
            stand_in.ped = Body::Loading {
                model: stand_in.model,
                frames: 0,
            };
        }
        let name = stand_in.name(*id);
        step(
            game,
            &mut stand_in.ped,
            pose.position(),
            heading,
            false,
            &mut starts,
            &|| name.clone(),
        );
        let Some(guid) = stand_in.ped.live() else {
            continue;
        };
        if stand_in.live_since.is_none() {
            stand_in.live_since = Some(seen.now);
        }
        // Gone from the game (cleaned up, swept, removed by anything): made again after a
        // short rest, with a new making number.
        match presence(stand_in.seen_valid, game.valid(guid)) {
            Presence::There => stand_in.seen_valid = true,
            Presence::Gone => {
                if worth_telling(stand_in.making) {
                    tracing::warn!(
                        "stand-in of player {}: it is gone from the game (made {} times so far); \
                         making it again",
                        id.get(),
                        stand_in.making
                    );
                }
                let making = next_making(made, *id);
                if let Some(car) = restart(stand_in, Body::Resting(REMAKE_FRAMES), making) {
                    game.delete(car);
                }
                continue;
            }
            Presence::NeverThere => {
                if first(&name, Told::Invalid) {
                    tracing::warn!(
                        "{name}: its value {guid:032X} names no live entity of the game; the \
                         natives given it do nothing"
                    );
                }
            }
        }
        let ped = entity(guid);
        // Dead: it lies there until its player is alive again, then a new one is made.
        if pose.action().has(action::DEAD) {
            die(game, stand_in, &Value::Null);
            continue;
        }
        if stand_in.dead {
            game.delete(guid);
            let making = next_making(made, *id);
            let model = stand_in.model;
            if let Some(car) = restart(stand_in, Body::Loading { model, frames: 0 }, making) {
                game.delete(car);
            }
            continue;
        }
        // Its player's model changed (or is known now): made again with it once it is loaded,
        // the old ped kept until then.
        if follow_model(game, stand_in, pose.model(), &name) {
            game.delete(guid);
            let making = next_making(made, *id);
            let model = stand_in.model;
            if let Some(car) = restart(stand_in, Body::Loading { model, frames: 0 }, making) {
                game.delete(car);
            }
            continue;
        }
        if !stand_in.owned {
            own(game, &ped);
            stand_in.owned = true;
        }
        if let Some(live_since) = stand_in.live_since
            && check_due(live_since, stand_in.checked, seen.now)
        {
            stand_in.checked = Some(seen.now);
            check(game, *id, stand_in, guid, pose, seen);
        }
        // In a shared vehicle: this game's copy of it seats the stand-in.
        if let Some(seated) = registry::rider(*id) {
            leave_car(game, stand_in);
            stand_in.seated = Some(seated);
            stand_in.tasked = None;
            stand_in.told = "sit in a shared vehicle";
            continue;
        }
        follow(game, stand_in, &ped, pose, &copies, &mut starts);
    }
}

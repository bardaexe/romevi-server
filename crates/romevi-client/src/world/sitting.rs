// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player's sit, for the other games (`romevi_session::sit`): when the game has the
//! player in a scenario (a bench, a chair, a rail to lean on) and they have settled in it, the
//! seat goes to the server (`player.sit`): the scenario point the game says they use, its place,
//! heading and type, or where they settled when it names none. When they stand up, die, get in
//! a vehicle or move off the seat, the server hears that they no longer sit. It is told only when
//! it changes ([`watch`] decides, without the game).
//!
//! Natives, not yet checked in the game: `IS_PED_USING_ANY_SCENARIO` every frame while the
//! player is on foot; once they settle, `_GET_SCENARIO_POINT_PED_IS_USING`, then that point's
//! `_GET_SCENARIO_POINT_COORDS` and `_GET_SCENARIO_POINT_HEADING` (world space), and
//! `_GET_SCENARIO_POINT_TYPE_PED_IS_USING`.

#[cfg(test)]
mod tests;
mod watch;

use std::sync::Mutex;
use std::time::Instant;

use romevi_session::action;
use romevi_session::packet::ToServer;
use romevi_session::sit::Sit;
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::{Game, native};
use watch::{Point, Seen, Watch};

/// The flags of a player who cannot be sitting: in a vehicle, dead, limp, off the ground or in
/// the water.
const NOT_SEATED: u16 = action::IN_VEHICLE
    | action::DEAD
    | action::RAGDOLL
    | action::IN_AIR
    | action::JUMPING
    | action::CLIMBING
    | action::SWIMMING;

#[derive(Default)]
struct State {
    watch: Watch,
    /// The sit the server was told last.
    told: Option<Sit>,
    outbox: Vec<ToServer>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(work: impl FnOnce(&mut State) -> R) -> R {
    let mut state = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    work(state.get_or_insert_with(State::default))
}

/// What to tell the server when the player sits at `now` after `told`: none when it is the same.
fn report(told: &mut Option<Sit>, now: Option<Sit>) -> Option<ToServer> {
    if *told == now {
        return None;
    }
    *told = now;
    Some(ToServer::Sit { sit: now })
}

/// Once a frame: the player's sit watched, and told when it changed. Out of the world, or with
/// no reading, the player sits nowhere.
pub(crate) fn tick(game: &Game, in_world: bool, reading: Option<&Reading>) {
    let now = Instant::now();
    let sit = match reading.filter(|_| in_world) {
        Some(reading) => {
            let able = reading.ride.is_none() && reading.flags & NOT_SEATED == 0;
            let using = able
                && game.bool(
                    native!("IS_PED_USING_ANY_SCENARIO"),
                    &[reading.ped.clone(), json!(false)],
                );
            let point = || point_of(game, reading);
            let seen = Seen {
                able,
                using,
                position: reading.position,
                // As the game's own headings: radians.
                heading: reading.heading.to_radians(),
                point: &point,
            };
            with(|state| state.watch.step(&seen, now))
        }
        None => with(|state| {
            state.watch = Watch::default();
            None
        }),
    };
    with(|state| {
        if let Some(packet) = report(&mut state.told, sit) {
            state.outbox.push(packet);
        }
    });
}

/// The seat the game says the player uses: its scenario point's place and heading, and the
/// scenario's type. Without a point, the type alone at the player's own place.
fn point_of(game: &Game, reading: &Reading) -> Option<Point> {
    let ped = &reading.ped;
    let scenario = game
        .int(
            native!("_GET_SCENARIO_POINT_TYPE_PED_IS_USING"),
            std::slice::from_ref(ped),
        )
        .map_or(0, |scenario| scenario as u32);
    let point = game
        .call(
            native!("_GET_SCENARIO_POINT_PED_IS_USING"),
            &[ped.clone(), json!(false)],
        )
        .and_then(|results| results.into_iter().next())
        .filter(named);
    let Some(point) = point else {
        return (scenario != 0).then_some(Point {
            at: reading.position,
            heading: reading.heading.to_radians(),
            scenario,
        });
    };
    let world = [point.clone(), json!(true)];
    let at = game.vector(native!("_GET_SCENARIO_POINT_COORDS"), &world)?;
    let heading = game
        .float(native!("_GET_SCENARIO_POINT_HEADING"), &world)
        .unwrap_or(reading.heading.to_radians());
    Some(Point {
        at,
        heading,
        scenario,
    })
}

/// Whether a native's answer names something: not null, 0 or an empty text.
fn named(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Number(number) => number.as_i64() != Some(0),
        Value::String(text) => !text.is_empty() && text.chars().any(|c| c != '0'),
        _ => true,
    }
}

/// What the server is to hear of the player's sit.
pub(crate) fn requests() -> Vec<ToServer> {
    with(|state| std::mem::take(&mut state.outbox))
}

/// A seat taken back: the next server hears the sit afresh.
pub(crate) fn clear() {
    with(|state| *state = State::default());
}

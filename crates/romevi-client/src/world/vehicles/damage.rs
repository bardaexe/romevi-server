// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's visible damage (`romevi_session::vehicle_damage`): its broken windows, doors
//! broken off and burst tyres, read where it is simulated and brought about on every copy, with
//! a repair when its parts or its body are whole again.
//!
//! - **Read** ([`report`]): a native call a part, so at most every [`READ_EVERY`]; at once when
//!   the body has just become whole (a repair: the game mends the body a moment after it). The
//!   parts the model lacks, which read broken on some models, are learnt when this game takes
//!   the vehicle over and after a repair, and never sent.
//! - **Shown** ([`follow`]): only what is new is broken; a part mended, or a dented copy whose
//!   body is whole again, is repaired with the game's whole repair and what is still broken is
//!   broken again. A wreck is left to the wreck's own order.
//!
//! Needs checking in the game: that `IS_VEHICLE_DOOR_DAMAGED` answers a door broken off, that
//! the wheels 0 to 5 are each model's, that the natives break an invincible copy, and that a
//! repaired copy shows no dents.

use std::time::{Duration, Instant};

use romevi_session::vehicle_damage::{
    self, Applied, DOORS, TYRES, WHOLE_BODY, WINDOWS, door, tyre, window,
};
use serde_json::{Value, json};

use crate::game::{Game, native};

/// How often a simulated vehicle's parts are read: each part is a native call.
const READ_EVERY: Duration = Duration::from_millis(500);
/// The damage `SET_VEHICLE_TYRE_BURST` does to a burst tyre: the game's most.
const TYRE_BURST_DAMAGE: f32 = 1000.0;

/// What a copy keeps of its damage between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Kept {
    /// What it has been brought to, or as this game read it while simulating it.
    applied: Applied,
    /// The parts read last, and when: what is sent between reads.
    read: Option<(Instant, u32)>,
    /// The parts it lacks (`vehicle_damage::lacking`).
    lacks: u32,
    /// To learn what it lacks on the next read with its body whole, against this damage of the
    /// server's: set when this game takes it over and after a repair.
    learn: Option<u32>,
    /// Its body read whole last time.
    whole: bool,
}

/// This game simulates the vehicle from now on, with the server's `known` damage: what else
/// reads broken is what it lacks.
pub(super) fn start(kept: &mut Kept, known: u32) {
    kept.learn = Some(known);
    kept.read = None;
}

/// The damage this game sends of the vehicle it simulates, with its body's health `body`.
pub(super) fn report(
    game: &Game,
    vehicle: &Value,
    kept: &mut Kept,
    body: f32,
    now: Instant,
) -> u32 {
    let whole = body >= WHOLE_BODY;
    let mended = whole && !kept.whole;
    if mended {
        kept.learn.get_or_insert(0);
    }
    kept.whole = whole;
    let stale = kept
        .read
        .is_none_or(|(at, _)| now.saturating_duration_since(at) >= READ_EVERY);
    let read = match kept.read {
        Some((_, parts)) if !stale && !mended => parts,
        _ => {
            let parts = read_parts(game, vehicle);
            kept.read = Some((now, parts));
            parts
        }
    };
    if whole && let Some(known) = kept.learn.take() {
        kept.lacks = vehicle_damage::lacking(read, known);
    }
    let (sent, lacks) = vehicle_damage::sent(read, kept.lacks);
    kept.lacks = lacks;
    kept.applied = Applied {
        parts: sent,
        dented: !whole,
    };
    sent
}

/// Bring the copy to the server's `wanted` damage with its body at `body`.
pub(super) fn follow(game: &Game, vehicle: &Value, kept: &mut Kept, wanted: u32, body: f32) {
    let (step, after) = vehicle_damage::follow(kept.applied, wanted, body);
    if step.repair {
        game.run(native!("SET_VEHICLE_FIXED"), std::slice::from_ref(vehicle));
        // The parts it lacks read broken again after a repair: learnt anew once it is whole.
        kept.learn = Some(wanted);
        kept.read = None;
    }
    if step.breaks != 0 {
        breaks(game, vehicle, step.breaks);
    }
    kept.applied = after;
}

/// The parts that read broken: windows not intact, doors broken off, tyres burst.
fn read_parts(game: &Game, vehicle: &Value) -> u32 {
    let mut parts = 0;
    for index in 0..WINDOWS {
        if !game.bool(
            native!("IS_VEHICLE_WINDOW_INTACT"),
            &[vehicle.clone(), json!(index)],
        ) {
            parts |= window(index);
        }
    }
    for index in 0..DOORS {
        if game.bool(
            native!("IS_VEHICLE_DOOR_DAMAGED"),
            &[vehicle.clone(), json!(index)],
        ) {
            parts |= door(index);
        }
    }
    for index in 0..TYRES {
        if game.bool(
            native!("IS_VEHICLE_TYRE_BURST"),
            &[vehicle.clone(), json!(index), json!(false)],
        ) {
            parts |= tyre(index);
        }
    }
    parts
}

/// Break `parts` on the copy.
fn breaks(game: &Game, vehicle: &Value, parts: u32) {
    for index in (0..WINDOWS).filter(|&index| parts & window(index) != 0) {
        game.run(
            native!("SMASH_VEHICLE_WINDOW"),
            &[vehicle.clone(), json!(index)],
        );
    }
    for index in (0..DOORS).filter(|&index| parts & door(index) != 0) {
        // Taken off whole: a door left lying would be a loose object in this game only.
        game.run(
            native!("SET_VEHICLE_DOOR_BROKEN"),
            &[vehicle.clone(), json!(index), json!(true)],
        );
    }
    for index in (0..TYRES).filter(|&index| parts & tyre(index) != 0) {
        game.run(
            native!("SET_VEHICLE_TYRE_BURST"),
            &[
                vehicle.clone(),
                json!(index),
                json!(false),
                json!(TYRE_BURST_DAMAGE),
            ],
        );
    }
}

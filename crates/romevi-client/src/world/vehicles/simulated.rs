// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy this game simulates, in the frame's vehicle step (`super::tick`): what the server
//! changed taken up, and its state read back for the report.

use std::time::Instant;

use romevi_session::entity::{self, Body, PackedBody, Report, Take, door, take};
use romevi_session::remote::{self, INTERPOLATION_DELAY};
use serde_json::Value;

use crate::game::Game;

use super::body::{copy_state, let_go, take_up};
use super::copies::Copy;
use super::lights;

/// A copy this game simulates: a new generation (a hand-over, or a resource's change) taken up
/// once, as far as the server names it, and its state read back for the report. The car this
/// game brought in is where it is.
pub(super) fn simulate(
    game: &Game,
    copy: &mut Copy,
    vehicle: &Value,
    shared: &entity::Shared,
    reports: &mut Vec<Report>,
) {
    let now = Instant::now();
    // A door that is off, or that the copy does not have, is neither opened, shut nor said to be
    // open.
    let condition = shared.detail.vehicle_detail().condition;
    let known = copy.doors.of_vehicle(game, vehicle, condition.repairs, now);
    let there = known.unwrap_or(0) & !condition.doors_off;
    // Held still while no game simulated it; what an event's script brought in is the script's.
    let anew = copy.generation != shared.generation && !(copy.scripted && copy.generation == 0);
    if anew && !shared.detail.vehicle_detail().frozen {
        let_go(game, vehicle);
    }
    let over = std::mem::take(&mut copy.taken_over);
    if let Some(mut take) = to_take(copy, shared) {
        if over && goes_on(game, vehicle, &shared.body) {
            take.parts &= !(take::POSITION | take::HEADING | take::TILT);
        }
        take.doors &= there;
        let swinging = take_up(game, vehicle, (&shared.body, take), there);
        copy.held.hold(swinging, shared.body.doors, now);
    }
    let Some(mut state) = copy_state(game, vehicle, shared.body.flags, there) else {
        return;
    };
    let every_door_shut = state.doors == 0 && shared.body.doors & there != 0;
    state.doors = if known.is_none() || every_door_shut && copy.doors.lost(game, vehicle, now) {
        // Without a list of doors the copy says nothing of them: they stay as the server has them.
        shared.body.doors & !condition.doors_off
    } else {
        copy.held.report(state.doors, now) & there
    };
    if let Ok(body) = PackedBody::pack(&state) {
        lights::note_sent(&mut copy.following.shown, shared.id, &state, now);
        reports.push(Report {
            id: shared.id,
            generation: shared.generation,
            body,
        });
    }
}

/// Whether the copy goes on from where it is when this game gets it: its speed explains how far it is
/// from there (a copy follows a little behind). Put there, a fast car would leap forward.
fn goes_on(game: &Game, vehicle: &Value, wanted: &Body) -> bool {
    super::follow::read(game, vehicle).is_some_and(|seen| {
        let copy = Body {
            position: seen.position,
            velocity: seen.velocity,
            ..*wanted
        };
        remote::on_its_way(wanted, &copy, INTERPOLATION_DELAY)
    })
}

/// What `copy` takes up of the server's state now, if anything: what a new generation names, and the
/// doors once a list of them came late.
fn to_take(copy: &mut Copy, shared: &entity::Shared) -> Option<Take> {
    let late = copy.doors.came_late();
    let new = copy.generation != shared.generation;
    let take = match copy.generation {
        _ if !new => None,
        // The car this game brought in is as it is, and so is what an event's script made.
        0 if copy.adopted || copy.scripted => None,
        // A copy new to this game starts from the whole of the server's state.
        0 => Some(Take::ALL),
        _ => Some(shared.take),
    };
    copy.generation = shared.generation;
    if late {
        let doors = Take::doors(door::KNOWN);
        return Some(take.map_or(doors, |take| take.with(doors)));
    }
    take
}

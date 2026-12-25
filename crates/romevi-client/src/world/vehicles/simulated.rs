// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A copy this game simulates, in the frame's vehicle step (`super::tick`): what the server
//! changed taken up, and its state read back for the report.

use std::time::Instant;

use romevi_session::entity::{self, PackedBody, Report, Take};
use serde_json::Value;

use crate::game::Game;

use super::body::{copy_state, take_up};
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
    let there = copy.doors.of_vehicle(game, vehicle, condition.repairs);
    let doors_there = there & !condition.doors_off;
    if copy.generation != shared.generation {
        if copy.generation != 0 || !copy.adopted {
            // A copy new to this game starts from the whole of the server's state.
            let mut take = if copy.generation == 0 {
                Take::ALL
            } else {
                shared.take
            };
            take.doors &= doors_there;
            let swinging = take_up(game, vehicle, (&shared.body, take), there);
            copy.held.hold(swinging, shared.body.doors, now);
        }
        copy.generation = shared.generation;
    }
    let Some(mut state) = copy_state(game, vehicle, shared.body.flags, there) else {
        return;
    };
    state.doors = copy.held.report(state.doors, now) & doors_there;
    if let Ok(body) = PackedBody::pack(&state) {
        lights::note_sent(&mut copy.following.shown, shared.id, &state, now);
        reports.push(Report {
            id: shared.id,
            generation: shared.generation,
            body,
        });
    }
}

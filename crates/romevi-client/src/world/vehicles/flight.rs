// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle copy in the flight recorder: before it is put where the views have it, where the
//! game had it (read only when a sample is due).

use std::time::Instant;

use romevi_session::entity;
use serde_json::{Value, json};

use crate::game::Game;
use crate::game::motion::distance;
use crate::game::native;
use crate::platform::recorder::{self, Sample, Track};

/// A copy the game had farther than this (metres) from where the views want it is counted as
/// snapped when it is put there: more than a fast car covers in a slow frame.
pub(super) const SNAP_DISTANCE: f32 = 10.0;

/// The recorder's sample of the copy `vehicle` of `shared`, which is about to be put in place.
pub(super) fn observe(game: &Game, vehicle: &Value, shared: &entity::Shared) {
    let now = Instant::now();
    let track = Track::Vehicle(shared.id.get());
    if !recorder::due(track, now) {
        return;
    }
    let actual = game.vector(
        native!("GET_ENTITY_COORDS"),
        &[vehicle.clone(), json!(true)],
    );
    let wanted = shared.body.position;
    recorder::record(
        track,
        Sample {
            at: now,
            wanted,
            heading: shared.body.heading(),
            actual,
            told: "put",
            snapped: actual.is_some_and(|at| distance(at, wanted) > SNAP_DISTANCE),
        },
    );
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a game takes up of the server's body of an entity it simulates when the generation
//! rises: the parts the server names ([`Take`]) and only those, so a resource's change does not
//! put a moving entity back where the server last had it. The whole body when it is handed to
//! this game.

use romevi_session::entity::{Body, Take, take};
use serde_json::{Value, json};

use crate::game::local::ROTATION_ORDER;
use crate::game::motion::vector;
use crate::game::{Game, native};

/// Write to `entity` where it is, which way it faces and how it moves, as far as `parts` (the
/// [`take`] bits) name them. Pitch and roll come with the heading as one rotation (the game's
/// order 2); a ped's caller leaves [`take::TILT`] out, so it stays upright.
pub(crate) fn place(game: &Game, entity: &Value, body: &Body, parts: Take) {
    if parts.has(take::POSITION) {
        game.run(
            native!("SET_ENTITY_COORDS_NO_OFFSET"),
            &[
                entity.clone(),
                vector(body.position),
                json!(false),
                json!(false),
                json!(false),
                json!(0.0),
            ],
        );
    }
    if parts.has(take::TILT) {
        game.run(
            native!("SET_ENTITY_ROTATION"),
            &[
                entity.clone(),
                vector(body.rotation),
                json!(ROTATION_ORDER),
                json!(true),
            ],
        );
    } else if parts.has(take::HEADING) {
        game.run(
            native!("SET_ENTITY_HEADING"),
            &[entity.clone(), json!(body.heading())],
        );
    }
    if parts.has(take::VELOCITY) {
        game.run(
            native!("SET_ENTITY_VELOCITY"),
            &[entity.clone(), vector(body.velocity)],
        );
    }
}

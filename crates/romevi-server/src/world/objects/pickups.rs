// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pickups: what a game is answered when its player takes one, and what resources hear.
use std::time::Duration;

use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use serde_json::json;

use crate::world::entities::Refusal;

pub(crate) const PICKING_UP: &str = "romevi:pickingUp";
pub(crate) const PICKUP: &str = "romevi:pickup";
pub(crate) const COLLECTED: &str = "romevi:pickupCollected";
pub(crate) const RESPAWNED: &str = "romevi:pickupRespawned";
/// A player takes a pickup from within this of it, by the server's place for them.
pub(crate) const PICKUP_REACH: f32 = 3.0;
/// The longest a pickup takes to come back.
pub(crate) const MAX_RESPAWN: Duration = Duration::from_secs(24 * 60 * 60);

/// The answer to a game's `pickup.take`: granted, or refused with `code`.
pub(crate) fn answer(entity: EntityId, refused: Option<Refusal>) -> Option<Event> {
    Event::new(
        PICKUP,
        vec![json!({
            "entity": entity.get(),
            "granted": refused.is_none(),
            "code": refused.map_or(0, |code| code as u32),
        })],
    )
    .ok()
}

/// A pickup came back: resources hear it.
pub(crate) fn respawned(entity: EntityId) -> Option<(u64, Event)> {
    Event::new(RESPAWNED, vec![json!({"pickup": entity.get()})])
        .ok()
        .map(|event| (0, event))
}

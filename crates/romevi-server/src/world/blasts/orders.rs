// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the blast referee orders games and tells resources; the claims are judged by the hub
//! (`world::rules::blasts`).
//!
//! Orders to games, as events on the push stream:
//!
//! - `romevi:explosion` `{kind, at, scale, owner, weapon, projectile}`: show this explosion.
//!   `owner` is the player blamed (0: nobody); `projectile` the server's id of the launch it ends
//!   (0: none), whose copy goes. Sent to every game within [`EXPLOSION_RANGE`] but the
//!   claimer's, which showed it already.
//! - `romevi:projectile` `{id, owner, weapon, at, velocity}`: fly a copy of this launch. Sent to
//!   the games near its path but the thrower's.
//! - `romevi:fire` `{at, owner, player, vehicle, weapon}`: start this fire: on the player
//!   `player`, on the shared vehicle `vehicle`, or else in the world at `at` (0: none). Sent to
//!   the games within [`FIRE_RANGE`] but the claimer's.
//! - `romevi:blastRefused` `{claim, code, id}`: to the claimer, a claim the server did not take
//!   (`claim`: `explosion`, `projectile` or `fire`, a burn its game reported included; `code`:
//!   [`Refusal`]; `id`: the launch's number, for a projectile).
//! - The damage is phase 1's `romevi:damage` (`crate::world::fights`), with `cause` `explosion` or
//!   `fire`.
//!
//! Events for resources, with the claimer as `source` (0 for the server's own):
//! `romevi:explosion`, `romevi:projectile`, `romevi:fire`; the damage is `romevi:playerDamaged`
//! with `cause`, and deaths `romevi:playerDied`. A shared vehicle's explosion also raises
//! `romevi:vehicleDestroyed` (`crate::world::vehicles`).
use romevi_session::PlayerId;
use romevi_session::blast::Refusal;
use romevi_session::resource::Event;
use serde_json::{Value, json};

use crate::world::decisions::Decisions;

pub(crate) const EXPLOSION: &str = "romevi:explosion";
pub(crate) const PROJECTILE: &str = "romevi:projectile";
pub(crate) const FIRE: &str = "romevi:fire";
pub(crate) const REFUSED: &str = "romevi:blastRefused";

pub(crate) fn id_or_zero(player: Option<PlayerId>) -> u64 {
    player.map_or(0, PlayerId::get)
}

pub(crate) fn id_or_null(player: Option<PlayerId>) -> Value {
    player.map_or(Value::Null, |p| json!(p.get()))
}

pub(crate) fn event(name: &str, body: Value) -> Option<Event> {
    Event::new(name, vec![body]).ok()
}

/// Tell the claimer its claim was not taken.
pub(crate) fn refuse(
    decisions: &mut Decisions,
    claimer: PlayerId,
    claim: &str,
    refusal: Refusal,
    id: u64,
) {
    if let Some(order) = event(
        REFUSED,
        json!({"claim": claim, "code": refusal as u32, "id": id}),
    ) {
        decisions.order([claimer], &order);
    }
}

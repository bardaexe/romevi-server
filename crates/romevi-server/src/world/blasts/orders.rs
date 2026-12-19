// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the blast referee orders games and tells resources; the claims are judged by the hub
//! (`world::rules::blasts`).
//!
//! Orders to games (`romevi_session::order`):
//!
//! - `Order::Explosion`: show this explosion. `owner` is the player blamed (0: nobody);
//!   `projectile` the server's id of the launch it ends (0: none), whose copy goes. Sent to every
//!   game within [`EXPLOSION_RANGE`] but the claimer's, which showed it already.
//! - `Order::Projectile`: fly a copy of this launch. Sent to the games near its path but the
//!   thrower's.
//! - `Order::Fire`: start this fire: on the player `player`, on the shared vehicle `vehicle`, or
//!   else in the world at `at` (0: none). Sent to the games within [`FIRE_RANGE`] but the
//!   claimer's.
//! - `Order::BlastRefused`: to the claimer, a claim the server did not take (`claim`, a burn its
//!   game reported among the fires; `code`: [`Refusal`]; `id`: the launch's number, for a
//!   projectile).
//! - The damage is phase 1's `Order::Damage` (`crate::world::fights`), with its `cause`.
//!
//! Events for resources, with the claimer as `source` (0 for the server's own):
//! `romevi:explosion`, `romevi:projectile`, `romevi:fire`; the damage is put to the resources
//! before it is dealt, with `cause` (`crate::world::rules::harm`), and deaths `romevi:playerDied`. A shared vehicle's explosion also raises
//! `romevi:vehicleDestroyed` (`crate::world::vehicles`).
use romevi_session::PlayerId;
use romevi_session::blast::Refusal;
use romevi_session::order::{BlastRefused, Claim, Order};
use romevi_session::resource::Event;
use serde_json::{Value, json};

use crate::world::decisions::Decisions;

pub(crate) const EXPLOSION: &str = "romevi:explosion";
pub(crate) const PROJECTILE: &str = "romevi:projectile";
pub(crate) const FIRE: &str = "romevi:fire";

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
    claim: Claim,
    refusal: Refusal,
    id: u64,
) {
    let order = Order::BlastRefused(BlastRefused {
        claim,
        code: refusal as u32,
        id,
    });
    decisions.order([claimer], &order);
}

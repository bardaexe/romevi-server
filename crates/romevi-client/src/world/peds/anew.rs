// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When a shared ped's copy is of use: drawn, able to be written to, or made anew (its model did not
//! load, the game never seated it, or it was brought back to life).

use std::time::Instant;

use romevi_session::entity::{self, Take, take};

use super::copies::Copy;
use super::records::{self, Now};
use super::tick::Shown;
use crate::game::arming::Armed;
use crate::game::{Game, limp, making};

/// One of the streets whose model does not load waits for it: they are not made as the story's
/// player, or a street would be full of that one person.
pub(super) fn nobody_else(body: &mut making::Body, shared: &entity::Shared) {
    let fallback = matches!(body, making::Body::Loading { model, .. }
        if *model == making::FALLBACK_MODEL);
    if shared.street && fallback && shared.model != making::FALLBACK_MODEL {
        *body = making::Body::Resting(making::RETRY_FRAMES);
    }
}

/// Whoever is in the game is drawn (`super::seen`), before anything may leave them alone. Whether the
/// copy is of no use.
fn draw(game: &Game, copy: &mut Copy, entities: &[entity::Shared], this: &Shown) -> bool {
    let rides = !this.simulating && !this.dead;
    let ped = (this.shared, this.guid);
    super::seen::step(game, &mut copy.seen, ped, entities, rides)
}

/// A copy the game never seated goes, and is made anew after a rest.
fn rest(game: &Game, copy: &mut Copy, guid: u128) {
    game.delete(guid);
    copy.body = making::Body::Resting(making::RETRY_FRAMES);
    copy.seen = Default::default();
    copy.falls = Default::default();
    copy.knocked = Default::default();
    copy.simulating = None;
    copy.generation = 0;
    copy.applied = None;
    copy.task = None;
    copy.seated = None;
    copy.tasked = None;
    copy.armed = Armed::Unarmed;
}

/// The copy's ped is drawn, and whether it can be written to (`super::records`); said once when it
/// cannot. One the game never seated rests; one that was brought back to life is made again: a new
/// ped takes up all the server has of it.
pub(super) fn usable(
    game: &Game,
    copy: &mut Copy,
    entities: &[entity::Shared],
    this: &Shown,
) -> Now {
    let rises = copy.rising.due(copy.dead && !this.dead, Instant::now());
    if copy.dead && !this.dead {
        return if rises { Now::Remake } else { Now::Leave };
    }
    if draw(game, copy, entities, this) {
        let id = this.shared.id.get();
        tracing::info!(
            "shared ped {id}: the game does not seat it in its vehicle; made anew later"
        );
        rest(game, copy, this.guid);
        return Now::Leave;
    }
    let max_health = i64::from(this.detail.max_health);
    let whole = records::whole(game, this.guid, &this.ped, max_health);
    if !whole && copy.bare.is_none() {
        tracing::info!(
            "shared ped {}: the game keeps no health record for it and makes none now; left alone",
            this.shared.id.get()
        );
    }
    records::now(whole, &mut copy.bare, Instant::now())
}

/// Whether a dead ped this game simulates may have been brought back to life by what the server changed
/// (`take`), and is not shown so yet: the views are played back a little late, the generation is not. Its
/// report under the new generation would say it is dead, and the server would take that for a new death.
pub(super) fn may_revive(copy: &mut Copy, shared: &entity::Shared, take: Take) -> bool {
    if !copy.dead || !take.has(take::ENGINE_HEALTH) {
        return false;
    }
    let now = Instant::now();
    let since = match copy.reviving {
        Some((generation, since)) if generation == shared.generation => since,
        _ => now,
    };
    copy.reviving = Some((shared.generation, since));
    now.saturating_duration_since(since) < limp::RISES_AFTER
}

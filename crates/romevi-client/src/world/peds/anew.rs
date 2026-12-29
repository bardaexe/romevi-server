// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When a shared ped's copy is of use: drawn, able to be written to, or made anew (its model did not
//! load, the game never seated it, or it was brought back to life), and its clothes: put on it, or worn by
//! somebody who takes its place.

use std::time::Instant;

use romevi_session::Look;
use romevi_session::entity::{self, Take, take};
use serde_json::json;

use super::copies::Copy;
use super::records::{self, Now};
use super::riding::in_a_vehicle;
use super::tasks;
use super::tick::{Shown, hand_over};
use crate::game::arming::Armed;
use crate::game::settling::Settling;
use crate::game::{Game, entity as handle, limp, making, native};
use crate::world::look::successor::{self, Comes, Successor, Whose, Wish};
use crate::world::look::worn;
use crate::world::registry;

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

/// The copy in its ped's skin. One that wears another skin keeps it until somebody in the new one can take
/// its place; `this` is that person then.
pub(super) fn dressed<'a>(game: &Game, copy: &mut Copy, this: Shown<'a>) -> Shown<'a> {
    let id = this.shared.id.get();
    let name = || format!("shared ped {id}");
    let skin = super::skins::of(id);
    let who = (this.guid, copy.model);
    let Some(look) = worn::wear(&name, who, &mut copy.worn, skin.as_ref()) else {
        return this;
    };
    // The dead keep on what they died in.
    if this.dead || copy.dead {
        return this;
    }
    let wish = Wish {
        whose: Whose::Ped(id),
        ped: this.guid,
        look: &look,
        weapon: this.detail.weapon,
        at: this.shared.body.position,
        fastened: registry::entity_fastened(this.shared.id),
        // Knocked down: it falls as who it is.
        held: copy.knocked.active(),
    };
    match successor::step(game, &wish, Instant::now()) {
        Comes::NotYet => this,
        Comes::Never => {
            worn::put_on(&name, this.guid, look, &mut copy.worn);
            this
        }
        Comes::Now(successor) => taken_over(game, copy, this, (successor, look)),
    }
}

/// `successor`, dressed in `look`, is the copy from this frame on: all the server decided of it and the
/// task it has are given to them, and they go on with its animation where it is.
fn taken_over<'a>(
    game: &Game,
    copy: &mut Copy,
    this: Shown<'a>,
    (successor, look): (Successor, Look),
) -> Shown<'a> {
    let now = Instant::now();
    let running = copy.task.take();
    let phase = tasks::phase(game, &this.ped, &this.detail.task);
    let (guid, armed) = successor.take_place(game, this.guid, now);
    let this = Shown {
        guid,
        ped: handle(guid),
        ..this
    };
    copy.body = making::Body::Live(guid);
    copy.worn = worn::made_in(guid, look);
    copy.armed = armed;
    copy.settling = Settling::settled(guid, now);
    copy.bare = None;
    copy.riding.taken_over(in_a_vehicle(game, &this.ped));
    copy.simulating = None;
    hand_over(game, copy, &this);
    // The game says nothing of anybody's armour: the server's.
    let armour = this.shared.body.body.round() as i64;
    game.run(
        native!("SET_PED_ARMOUR"),
        &[this.ped.clone(), json!(armour)],
    );
    // A task begins again, but for an animation; one the server heard the end of is over.
    copy.task = running.filter(|(_, _, ended)| {
        *ended || phase.is_some_and(|at| tasks::go_on(game, guid, &this.detail.task, at))
    });
    this
}

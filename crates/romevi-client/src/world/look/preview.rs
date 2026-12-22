// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The preview person: a local person with a look, made at the order's place, frozen,
//! invincible and without collision, seen only in this game. The person shown stays until its
//! replacement is ready: the same look at another place or heading only moves it, a look of the
//! same model changes it in place ([`super::change`]), and another model (or a change that cannot
//! be made in place) makes a new person, dressed out of sight, that replaces it once dressed. At
//! most one making starts a second. While a change or a making is under way, newer orders wait
//! and only the newest is carried out next (the ones it replaced are answered as not made).
//! Removed when the player leaves the server's world.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::json;

use super::change::change_of;
use super::orders::{Shown, Wanted, answer, answer_made, take_preview};
use super::own::place;
use crate::game::dress::worn;
use crate::game::making::{Body, step};
use crate::game::{Game, entity, every_style, height, native};
use romevi_game::outfit::{Source, comes_off};

/// The least time between two preview persons' makings.
pub(crate) const MIN_BETWEEN_MAKINGS: Duration = Duration::from_secs(1);

/// What a preview order does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Model 0: the person goes, and what was under way for it.
    Remove,
    /// A change or a making is under way, or the last making was too recent: later.
    Wait,
    /// The same look: the person is moved and turned.
    Move,
    /// The same model: the person shown is changed in place.
    Change,
    /// Another model, a height taken away, or nobody shown: a new person is made.
    Make,
}

/// The plan for `wanted` when `current` is shown (none when nobody is, or when what it shows is
/// not known), `busy` a change or a making under way, `last_making` the last making's start.
pub(crate) fn plan(
    current: Option<&Wanted>,
    busy: bool,
    wanted: &Shown,
    last_making: Option<Instant>,
    now: Instant,
) -> Plan {
    let model = wanted.look.model;
    if model == 0 {
        return Plan::Remove;
    }
    if busy {
        return Plan::Wait;
    }
    match current {
        Some(shown)
            if shown.model == model
                && shown.pieces == wanted.look.pieces
                && shown.variants == wanted.look.variants
                && shown.height == wanted.look.height =>
        {
            Plan::Move
        }
        // A height is not taken away in place: the person is made anew.
        Some(shown) if shown.model == model && (shown.height == 0 || wanted.look.height != 0) => {
            Plan::Change
        }
        _ if may_make(last_making, now) => Plan::Make,
        _ => Plan::Wait,
    }
}

/// Whether a making may start at `now`, the last one started at `last`.
fn may_make(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= MIN_BETWEEN_MAKINGS)
}

/// A preview person: what it shows and its ped.
struct Person {
    shown: Shown,
    body: Body,
    /// Being dressed, then dressed.
    dressing: bool,
    /// A change in place did not take: what it shows is not known, so it is made anew.
    stale: bool,
}

#[derive(Default)]
struct Previews {
    current: Option<Person>,
    /// The order being carried out on the person shown, in place.
    changing: Option<Shown>,
    making: Option<Person>,
    /// The newest order, waiting for its turn.
    waiting: Option<Shown>,
    last_making: Option<Instant>,
}

static PREVIEWS: Mutex<Previews> = Mutex::new(Previews {
    current: None,
    changing: None,
    making: None,
    waiting: None,
    last_making: None,
});

/// Take a preview person away; one still being created is deleted once it comes
/// (`leftovers`).
fn remove(game: &Game, person: Option<Person>, now: Instant) {
    if let Some(person) = person {
        super::leftovers::abandon(game, person.body, now);
    }
}

/// Everything under way given up and answered as not made, and the people removed.
fn remove_all(game: &Game, previews: &mut Previews, now: Instant) {
    let Previews {
        current,
        changing,
        making,
        waiting,
        ..
    } = std::mem::take(previews);
    let making_order = making.as_ref().map(|person| person.shown.clone());
    for order in [changing, making_order, waiting].into_iter().flatten() {
        answer(order.look.token, false, Vec::new());
    }
    remove(game, current, now);
    remove(game, making, now);
}

/// Whether a preview person is shown or under way.
pub(super) fn holds() -> bool {
    let previews = PREVIEWS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    previews.current.is_some()
        || previews.making.is_some()
        || previews.changing.is_some()
        || previews.waiting.is_some()
}

/// Once a frame, on the main thread.
pub(super) fn tick(game: &Game, in_world: bool, now: Instant) {
    let mut previews = PREVIEWS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !in_world {
        if previews.current.is_some() || previews.making.is_some() {
            tracing::info!("look: the preview person goes (the player left the world)");
        }
        remove_all(game, &mut previews, now);
        return;
    }
    if let Some(shown) = take_preview()
        && let Some(replaced) = previews.waiting.replace(shown)
    {
        tracing::info!(
            "look: preview order {} replaced by a newer one before its turn",
            replaced.look.token
        );
        answer(replaced.look.token, false, Vec::new());
    }
    start(game, &mut previews, now);
    make(game, &mut previews, now);
    change(game, &mut previews);
}

/// The waiting order, carried out when its plan says so.
fn start(game: &Game, previews: &mut Previews, now: Instant) {
    let Some(shown) = previews.waiting.take() else {
        return;
    };
    let current = previews
        .current
        .as_ref()
        .filter(|person| !person.stale)
        .map(|person| &person.shown.look);
    let busy = previews.making.is_some() || previews.changing.is_some();
    match plan(current, busy, &shown, previews.last_making, now) {
        Plan::Wait => previews.waiting = Some(shown),
        Plan::Remove => {
            let token = shown.look.token;
            remove_all(game, previews, now);
            tracing::info!("look: preview person removed (order {token})");
            answer(token, true, Vec::new());
        }
        Plan::Move => {
            if let Some(current) = previews.current.as_mut() {
                if let Some(ped) = current.body.live() {
                    place(
                        game,
                        &entity(ped),
                        shown.position,
                        shown.heading.to_degrees(),
                    );
                }
                current.shown = shown.clone();
            }
            answer(shown.look.token, true, Vec::new());
        }
        Plan::Change => change_in_place(game, previews, shown, now),
        Plan::Make => begin_making(previews, shown, now),
    }
}

/// The person shown changed to `shown` in place; made anew when that cannot be.
fn change_in_place(game: &Game, previews: &mut Previews, shown: Shown, now: Instant) {
    let Some(current) = previews.current.as_ref() else {
        return begin_making(previews, shown, now);
    };
    let ped = current.body.live();
    let change = ped.and_then(|ped| worn(game, ped)).and_then(|worn| {
        change_of(
            &worn,
            &current.shown.look.pieces,
            &shown.look.pieces,
            &recoloured(&current.shown.look, &shown.look),
            comes_off,
        )
    });
    let (Some(ped), Some(change)) = (ped, change) else {
        if may_make(previews.last_making, now) {
            begin_making(previews, shown, now);
        } else {
            previews.waiting = Some(shown);
        }
        return;
    };
    tracing::info!(
        "look: changing the preview person in place: {} pieces off, {} on (order {})",
        change.gone.len(),
        change.put.len(),
        shown.look.token
    );
    place(
        game,
        &entity(ped),
        shown.position,
        shown.heading.to_degrees(),
    );
    every_style::change(ped, shown.look.model, &shown.look.pieces, change);
    crate::game::dress::colour(ped, &shown.look.variants);
    previews.changing = Some(shown);
}

/// The pieces of both `current` and `wanted` whose colour differs.
fn recoloured(current: &Wanted, wanted: &Wanted) -> Vec<u32> {
    let colour = |look: &Wanted, piece: u32| {
        look.variants
            .iter()
            .find(|(of, _)| *of == piece)
            .map(|(_, key)| *key)
    };
    wanted
        .pieces
        .iter()
        .copied()
        .filter(|&piece| current.pieces.contains(&piece))
        .filter(|&piece| colour(current, piece) != colour(wanted, piece))
        .collect()
}

fn begin_making(previews: &mut Previews, shown: Shown, now: Instant) {
    previews.last_making = Some(now);
    tracing::info!(
        "look: making a preview person, model {:016X} with {} pieces (order {})",
        shown.look.model,
        shown.look.pieces.len(),
        shown.look.token
    );
    let model = shown.look.model;
    previews.making = Some(Person {
        shown,
        body: Body::Loading { model, frames: 0 },
        dressing: false,
        stale: false,
    });
}

/// One frame of the person being made: made, set still and hidden, dressed; then it replaces the
/// one shown.
fn make(game: &Game, previews: &mut Previews, now: Instant) {
    let Some(person) = previews.making.as_mut() else {
        return;
    };
    let token = person.shown.look.token;
    let mut starts = 0;
    step(
        game,
        &mut person.body,
        person.shown.position,
        person.shown.heading.to_degrees(),
        false,
        &mut starts,
        &|| format!("preview person of order {token}"),
    );
    if super::own::making_failed(&person.body, person.shown.look.model) {
        tracing::warn!("look: the preview person could not be made (order {token})");
        let failed = previews.making.take();
        remove(game, failed, now);
        answer(token, false, Vec::new());
        return;
    }
    let Some(ped) = person.body.live() else {
        return;
    };
    if !person.dressing {
        person.dressing = true;
        still(game, ped);
        super::dress_in(ped, &person.shown.look, Source::Preview);
        return;
    }
    let Some(dressed) = every_style::take(ped) else {
        if !every_style::busy(ped) {
            super::dress_in(ped, &person.shown.look, Source::Preview);
        }
        return;
    };
    let made = previews.making.take();
    if !dressed.done {
        remove(game, made, now);
        answer(token, false, dressed.told());
        return;
    }
    let heightless = made
        .as_ref()
        .is_some_and(|person| !stand_tall(game, ped, &person.shown));
    game.run(native!("SET_ENTITY_VISIBLE"), &[entity(ped), json!(true)]);
    remove(game, previews.current.take(), now);
    tracing::info!("look: preview person shown (order {token})");
    previews.current = made;
    answer_made(token, dressed.told(), heightless);
}

/// One frame of the change in place: once dressed, the person shows the new look; a change
/// that did not take is made anew.
fn change(game: &Game, previews: &mut Previews) {
    let Some(token) = previews.changing.as_ref().map(|shown| shown.look.token) else {
        return;
    };
    let ped = previews
        .current
        .as_ref()
        .and_then(|person| person.body.live())
        .filter(|ped| game.valid(*ped));
    let Some(ped) = ped else {
        tracing::info!("look: the preview person went during its change (order {token})");
        previews.changing = None;
        previews.current = None;
        answer(token, false, Vec::new());
        return;
    };
    let dressed = every_style::take(ped);
    if dressed.is_none() && every_style::busy(ped) {
        return;
    }
    let (Some(shown), Some(current)) = (previews.changing.take(), previews.current.as_mut()) else {
        return;
    };
    match dressed.filter(|dressed| dressed.done) {
        Some(dressed) => {
            tracing::info!("look: preview person changed (order {token})");
            let heightless = !stand_tall(game, ped, &shown);
            current.shown = shown;
            answer_made(token, dressed.told(), heightless);
        }
        None => {
            tracing::info!("look: the change in place did not take; made anew (order {token})");
            current.stale = true;
            match previews.waiting.as_ref() {
                Some(_) => answer(token, false, Vec::new()),
                None => previews.waiting = Some(shown),
            }
        }
    }
}

/// The preview person `ped` given the height `shown` asks for, then put at its place again, its
/// feet on the ground at its new size; whether this game could.
fn stand_tall(game: &Game, ped: u128, shown: &Shown) -> bool {
    if shown.look.height == 0 {
        return true;
    }
    let could = height::give_now(game, ped, shown.look.height);
    place(
        game,
        &entity(ped),
        shown.position,
        shown.heading.to_degrees(),
    );
    could
}

/// The preview person stays where it is put, out of sight until it is dressed: the
/// framework's, frozen, invincible, passed through.
fn still(game: &Game, ped: u128) {
    let value = entity(ped);
    game.run(
        native!("SET_ENTITY_AS_MISSION_ENTITY"),
        &[value.clone(), json!(true), json!(true)],
    );
    game.run(
        native!("SET_ENTITY_VISIBLE"),
        &[value.clone(), json!(false)],
    );
    game.run(
        native!("FREEZE_ENTITY_POSITION"),
        &[value.clone(), json!(true)],
    );
    game.run(
        native!("SET_ENTITY_INVINCIBLE"),
        &[value.clone(), json!(true)],
    );
    game.run(
        native!("SET_ENTITY_COLLISION"),
        &[value.clone(), json!(false), json!(false), json!(false)],
    );
    game.run(
        native!("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS"),
        &[value, json!(true)],
    );
}

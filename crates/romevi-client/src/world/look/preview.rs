// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The preview person: a local person with a look, made at the order's place, frozen,
//! invincible and without collision, seen only in this game. A new one is made and dressed
//! before the old one is deleted; at most one making starts a second; the same look at another
//! place or heading only moves it. Removed when the player leaves the server's world.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::outfit::Source;
use serde_json::json;

use super::orders::{Shown, answer, take_preview};
use super::own::place;
use crate::game::making::{Body, step};
use crate::game::{Game, entity, every_style, native};

/// The least time between two preview persons' makings.
pub(crate) const MIN_BETWEEN_MAKINGS: Duration = Duration::from_secs(1);

/// What a preview order does with the person shown now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Model 0: the person goes.
    Remove,
    /// The same look: the person is moved and turned.
    Move,
    /// Another look: a new person is made.
    Make,
}

/// The plan for `wanted` when `current` is shown (model and pieces).
pub(crate) fn plan(current: Option<(u64, &[u32])>, wanted: &Shown) -> Plan {
    if wanted.look.model == 0 {
        Plan::Remove
    } else if current == Some((wanted.look.model, wanted.look.pieces.as_slice())) {
        Plan::Move
    } else {
        Plan::Make
    }
}

/// A preview person: what it shows and its ped.
struct Person {
    shown: Shown,
    body: Body,
    /// Being dressed, then dressed.
    dressing: bool,
}

#[derive(Default)]
struct Previews {
    current: Option<Person>,
    making: Option<Person>,
    /// The newest order, waiting for the next making slot.
    waiting: Option<Shown>,
    last_making: Option<Instant>,
}

static PREVIEWS: Mutex<Previews> = Mutex::new(Previews {
    current: None,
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

/// Once a frame, on the main thread.
pub(super) fn tick(game: &Game, in_world: bool, now: Instant) {
    let mut previews = PREVIEWS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !in_world {
        let Previews {
            current, making, ..
        } = std::mem::take(&mut *previews);
        if current.is_some() || making.is_some() {
            tracing::info!("look: the preview person goes (the player left the world)");
        }
        remove(game, current, now);
        remove(game, making, now);
        return;
    }
    if let Some(shown) = take_preview()
        && let Some(replaced) = previews.waiting.replace(shown)
    {
        answer(replaced.look.token, false, Vec::new());
    }
    start(game, &mut previews, now);
    make(game, &mut previews, now);
}

/// The waiting order, carried out when it can be: removing and moving at once, a making once
/// a second.
fn start(game: &Game, previews: &mut Previews, now: Instant) {
    let Some(shown) = previews.waiting.take() else {
        return;
    };
    let current = previews
        .current
        .as_ref()
        .map(|person| (person.shown.look.model, person.shown.look.pieces.as_slice()));
    match plan(current, &shown) {
        Plan::Remove => {
            remove(game, previews.current.take(), now);
            if let Some(making) = previews.making.take() {
                answer(making.shown.look.token, false, Vec::new());
                remove(game, Some(making), now);
            }
            tracing::info!("look: preview person removed (order {})", shown.look.token);
            answer(shown.look.token, true, Vec::new());
        }
        Plan::Move => {
            if let Some(ped) = previews
                .current
                .as_ref()
                .and_then(|person| person.body.live())
            {
                place(
                    game,
                    &entity(ped),
                    shown.position,
                    shown.heading.to_degrees(),
                );
            }
            if let Some(current) = previews.current.as_mut() {
                current.shown = shown.clone();
            }
            answer(shown.look.token, true, Vec::new());
        }
        Plan::Make => {
            let due = previews
                .last_making
                .is_none_or(|last| now.saturating_duration_since(last) >= MIN_BETWEEN_MAKINGS);
            if !due {
                previews.waiting = Some(shown);
                return;
            }
            if let Some(making) = previews.making.take() {
                answer(making.shown.look.token, false, Vec::new());
                remove(game, Some(making), now);
            }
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
            });
        }
    }
}

/// One frame of the person being made: made, set still, dressed; then it replaces the one shown.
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
        every_style::dress(
            ped,
            person.shown.look.model,
            &person.shown.look.pieces,
            Source::Preview,
        );
        return;
    }
    let Some(dressed) = every_style::take(ped) else {
        if !every_style::busy(ped) {
            every_style::dress(
                ped,
                person.shown.look.model,
                &person.shown.look.pieces,
                Source::Preview,
            );
        }
        return;
    };
    let made = previews.making.take();
    if !dressed.done {
        remove(game, made, now);
        answer(token, false, dressed.missing);
        return;
    }
    remove(game, previews.current.take(), now);
    tracing::info!("look: preview person shown (order {token})");
    previews.current = made;
    answer(token, true, dressed.missing);
}

/// The preview person stays where it is put: the framework's, frozen, invincible, passed
/// through.
fn still(game: &Game, ped: u128) {
    let value = entity(ped);
    game.run(
        native!("SET_ENTITY_AS_MISSION_ENTITY"),
        &[value.clone(), json!(true), json!(true)],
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

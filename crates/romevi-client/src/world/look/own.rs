// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Becoming a look: the game's own model change does nothing here, so a ped of the look's model
//! is made where the player stands, dressed, and the player is moved into it
//! (`CHANGE_PLAYER_PED`); it is put at the old ped's place and heading. The story character is
//! hidden and frozen where it was (not deleted), a ped of an earlier look is deleted. Changes
//! are at least [`MIN_BETWEEN_CHANGES`] apart; the newest order wins. Then the server hears
//! `look.made`.
//!
//! Keeping: once a second, when the player's ped is not the made one (the game put the story
//! character back after a death or a loading screen), the player is moved back into it, or the
//! look is made again when its ped is gone. Each time is logged.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::outfit::Source;
use romevi_session::Look;
use serde_json::{Value, json};

use super::orders::{Wanted, answer, answer_made, take_become};
use super::{leftovers, vitals};
use crate::game::making::{Body, step};
use crate::game::{Game, entity, every_style, height, native};

/// The least time between two changes of the player's ped. Four changes in 14 seconds froze
/// and crashed the game, so changes are 8 seconds apart.
pub(crate) const MIN_BETWEEN_CHANGES: Duration = Duration::from_secs(8);

/// How often the player's ped is checked against the made one.
pub(crate) const KEEP_EVERY: Duration = Duration::from_secs(1);

/// The player whose ped is changed: this game's own.
const LOCAL_PLAYER: i64 = 0;

/// Where a look being made is.
enum Stage {
    Idle,
    /// Waiting to start: the player in the world, the last change long enough ago.
    Waiting(Wanted),
    /// Its ped being made.
    Making(Wanted, Body),
    /// Its ped being dressed.
    Dressing(Wanted, u128),
}

/// The look made, and its ped.
#[derive(Clone, Debug)]
struct Made {
    ped: u128,
    model: u64,
    pieces: Vec<u32>,
    variants: Vec<(u32, u32)>,
    height: u16,
}

/// The token of a look made again by the framework itself (no script waits for it).
const NO_TOKEN: u32 = 0;

struct Own {
    stage: Stage,
    made: Option<Made>,
    /// The story character, hidden while the player is a made person.
    story: Option<u128>,
    last_change: Option<Instant>,
    kept: Option<Instant>,
    /// The new body after a change, while its health is checked again.
    settling: Option<vitals::Settling>,
    /// How many times the player was moved into another ped for the server's look: made,
    /// cleared, or moved back into after the game gave another.
    body_changes: u64,
}

static OWN: Mutex<Own> = Mutex::new(Own {
    stage: Stage::Idle,
    made: None,
    story: None,
    last_change: None,
    kept: None,
    settling: None,
    body_changes: 0,
});

/// The look the server made the player, once they are it, at the height of its model: how tall
/// they are changes no picture of them.
pub(crate) fn current() -> Option<Look> {
    let own = OWN.lock().unwrap_or_else(|e| e.into_inner());
    own.made.as_ref().map(|made| Look {
        model: made.model,
        pieces: made.pieces.clone(),
        variants: made.variants.clone(),
        height: 0,
    })
}

/// Whether the player's ped may change now, `last` the last change.
pub(crate) fn may_change(now: Instant, last: Option<Instant>) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= MIN_BETWEEN_CHANGES)
}

/// What keeping a made look does once a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keeping {
    /// The player is the made person.
    Fine,
    /// The player is another ped and the made one is there: move back in.
    MoveBack,
    /// The made ped is gone: make the look again.
    Remake,
}

/// `player` the player's ped now, `made` the made one and whether it is still in the game.
pub(crate) fn keeping(player: Option<u128>, made: u128, made_there: bool) -> Keeping {
    if !made_there {
        Keeping::Remake
    } else if player == Some(made) {
        Keeping::Fine
    } else {
        Keeping::MoveBack
    }
}

/// Whether a body being made for `model` failed: resting, or the making fell back to another
/// model (the look's did not load).
pub(crate) fn making_failed(body: &Body, model: u64) -> bool {
    match body {
        Body::Resting(_) => true,
        Body::Loading { model: loading, .. } => *loading != model,
        Body::Creating(..) | Body::Live(_) => false,
    }
}

fn guid(value: &Value) -> Option<u128> {
    u128::from_str_radix(value.as_str()?, 16).ok()
}

/// Once a frame, on the main thread.
pub(super) fn tick(game: &Game, in_world: bool, now: Instant) {
    let mut own = OWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(wanted) = take_become() {
        replace(game, &mut own, wanted, now);
    }
    if !in_world {
        return;
    }
    if let Some(mut settling) = own.settling.take()
        && vitals::settle(game, &mut settling, now)
    {
        own.settling = Some(settling);
    }
    let stage = std::mem::replace(&mut own.stage, Stage::Idle);
    own.stage = match stage {
        Stage::Idle => {
            keep(game, &mut own, now);
            return;
        }
        Stage::Waiting(wanted) if !may_change(now, own.last_change) => Stage::Waiting(wanted),
        Stage::Waiting(wanted) if wanted.model == 0 => {
            back_to_story(game, &mut own, now);
            answer_unless_own(wanted.token, true, Vec::new());
            Stage::Idle
        }
        Stage::Waiting(wanted) => {
            tracing::info!(
                "look: making the player model {:016X} with {} pieces (order {})",
                wanted.model,
                wanted.pieces.len(),
                wanted.token
            );
            let model = wanted.model;
            Stage::Making(wanted, Body::loading(model))
        }
        Stage::Making(wanted, body) => making(game, wanted, body, now),
        Stage::Dressing(wanted, ped) => dressing(game, &mut own, wanted, ped, now),
    };
}

/// A newer look to become: what was under way for an older one is dropped and answered. A body
/// still being created is followed until it comes, then deleted (`leftovers`).
fn replace(game: &Game, own: &mut Own, wanted: Wanted, now: Instant) {
    let old = std::mem::replace(&mut own.stage, Stage::Waiting(wanted));
    let token = match old {
        Stage::Idle => return,
        Stage::Waiting(old) => old.token,
        Stage::Making(old, body) => {
            leftovers::abandon(game, body, now);
            old.token
        }
        Stage::Dressing(old, ped) => {
            leftovers::retire(game, ped, now);
            old.token
        }
    };
    tracing::info!("look: order {token} replaced by a newer one");
    answer_unless_own(token, false, Vec::new());
}

/// An answer to the server, unless the framework made the look again itself.
fn answer_unless_own(token: u32, made: bool, missing: Vec<u32>) {
    if token != NO_TOKEN {
        answer(token, made, missing);
    }
}

/// Where the player's ped stands and faces (radians).
fn player_place(game: &Game) -> Option<(Value, [f32; 3], f32)> {
    let ped = game.ped()?;
    let at = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(false)])?;
    let heading = game
        .float(native!("GET_ENTITY_HEADING"), std::slice::from_ref(&ped))
        .unwrap_or(0.0);
    Some((ped, at, heading))
}

/// One frame of making the look's ped at the player's place; dressed (hidden) once it is there.
fn making(game: &Game, wanted: Wanted, mut body: Body, now: Instant) -> Stage {
    let Some((_, at, heading)) = player_place(game) else {
        return Stage::Making(wanted, body);
    };
    let mut starts = 0;
    let token = wanted.token;
    step(game, &mut body, at, heading, false, &mut starts, &|| {
        format!("look of order {token}")
    });
    if making_failed(&body, wanted.model) {
        leftovers::abandon(game, body, now);
        tracing::warn!(
            "look: model {:016X} could not be made (order {token}); the player stays as they are",
            wanted.model
        );
        answer_unless_own(token, false, Vec::new());
        return Stage::Idle;
    }
    let Some(ped) = body.live() else {
        return Stage::Making(wanted, body);
    };
    let value = entity(ped);
    // The framework's own, out of sight and still while it is dressed.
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
        native!("SET_ENTITY_COLLISION"),
        &[value, json!(false), json!(false), json!(false)],
    );
    super::dress_in(ped, &wanted, Source::Successor);
    Stage::Dressing(wanted, ped)
}

/// One frame of dressing the look's ped; once dressed, the player is moved into it.
fn dressing(game: &Game, own: &mut Own, wanted: Wanted, ped: u128, now: Instant) -> Stage {
    let Some(dressed) = every_style::take(ped) else {
        if every_style::busy(ped) {
            return Stage::Dressing(wanted, ped);
        }
        // Dropped without a result (the session was cleared): dressed again.
        super::dress_in(ped, &wanted, Source::Successor);
        return Stage::Dressing(wanted, ped);
    };
    let bare = bare(&wanted.pieces, &dressed.missing);
    if bare {
        tracing::warn!(
            "look: order {}: the game took none of its {} pieces; the player is never moved into a bare body",
            wanted.token,
            wanted.pieces.len()
        );
    }
    // Out of sight and without collision still, so nothing is pushed by the body's new size.
    let heightless = !height::give_now(game, ped, wanted.height);
    if !dressed.done || bare || !move_in(game, own, ped, now) {
        leftovers::retire(game, ped, now);
        tracing::warn!(
            "look: order {} not made; the player stays as they are",
            wanted.token
        );
        answer_unless_own(wanted.token, false, dressed.told());
        return Stage::Idle;
    }
    tracing::info!(
        "look: the player is model {:016X} now (order {}, {} pieces missing)",
        wanted.model,
        wanted.token,
        dressed.missing.len()
    );
    own.made = Some(Made {
        ped,
        model: wanted.model,
        pieces: wanted.pieces,
        variants: wanted.variants,
        height: wanted.height,
    });
    if wanted.token != NO_TOKEN {
        answer_made(wanted.token, dressed.told(), heightless);
    }
    Stage::Idle
}

/// Whether a look with `pieces` that the game dressed without `missing` is a bare body: pieces
/// were asked for and the game took none of them. A player is never moved into one.
pub(super) fn bare(pieces: &[u32], missing: &[u32]) -> bool {
    !pieces.is_empty() && pieces.iter().all(|piece| missing.contains(piece))
}

/// Move the player into `ped` at their ped's place; the old ped is hidden (the story character)
/// or deleted (an earlier look's).
fn move_in(game: &Game, own: &mut Own, ped: u128, now: Instant) -> bool {
    let Some((old, at, heading)) = player_place(game) else {
        return false;
    };
    let kept = vitals::read(game, &old);
    let old = guid(&old);
    let value = entity(ped);
    place(game, &value, at, heading);
    game.run(native!("SET_ENTITY_VISIBLE"), &[value.clone(), json!(true)]);
    game.run(
        native!("FREEZE_ENTITY_POSITION"),
        &[value.clone(), json!(false)],
    );
    game.run(
        native!("SET_ENTITY_COLLISION"),
        &[value.clone(), json!(true), json!(true), json!(true)],
    );
    if !change_player_ped(game, own, ped) {
        return false;
    }
    own.last_change = Some(now);
    own.settling = kept.and_then(|kept| vitals::carry(game, ped, kept, now));
    let earlier = own.made.take().map(|made| made.ped);
    match old {
        Some(old) if Some(old) == earlier => leftovers::retire(game, old, now),
        Some(old) if old != ped => {
            if own.story.is_none() {
                own.story = Some(old);
            }
            hide(game, old, true);
        }
        _ => {}
    }
    if let Some(earlier) = earlier.filter(|earlier| *earlier != ped) {
        leftovers::retire(game, earlier, now);
    }
    true
}

/// Put `ped` at `at`, facing `heading` (radians).
pub(super) fn place(game: &Game, ped: &Value, at: [f32; 3], heading: f32) {
    game.run(
        native!("SET_ENTITY_COORDS"),
        &[
            ped.clone(),
            json!({"x": at[0], "y": at[1], "z": at[2]}),
            json!(false),
            json!(false),
            json!(false),
            json!(false),
        ],
    );
    game.run(
        native!("SET_ENTITY_HEADING"),
        &[ped.clone(), json!(heading)],
    );
}

/// Move this game's player into `ped`; a move that worked is counted in `own`.
fn change_player_ped(game: &Game, own: &mut Own, ped: u128) -> bool {
    let changed = game.bool(
        native!("CHANGE_PLAYER_PED"),
        &[
            json!(LOCAL_PLAYER),
            entity(ped),
            json!(true),
            json!(false),
            json!(false),
        ],
    );
    // The answer is not trusted alone: the player's ped is read back.
    let moved = changed || game.ped().as_ref().and_then(guid) == Some(ped);
    if moved {
        own.body_changes += 1;
    }
    moved
}

/// Hide the story character where it stands (or show it again).
fn hide(game: &Game, ped: u128, hidden: bool) {
    if !game.valid(ped) {
        return;
    }
    let value = entity(ped);
    game.run(
        native!("SET_ENTITY_VISIBLE"),
        &[value.clone(), json!(!hidden)],
    );
    game.run(
        native!("FREEZE_ENTITY_POSITION"),
        &[value.clone(), json!(hidden)],
    );
    game.run(
        native!("SET_ENTITY_COLLISION"),
        &[value, json!(!hidden), json!(!hidden), json!(!hidden)],
    );
}

/// The look cleared: the player is the story character again, where the made person stood.
fn back_to_story(game: &Game, own: &mut Own, now: Instant) {
    let Some(made) = own.made.take() else {
        return;
    };
    match own.story.take().filter(|story| game.valid(*story)) {
        Some(story) => {
            if let Some((_, at, heading)) = player_place(game) {
                place(game, &entity(story), at, heading);
            }
            hide(game, story, false);
            let kept = vitals::read(game, &entity(made.ped));
            if change_player_ped(game, own, story) {
                own.settling = kept.and_then(|kept| vitals::carry(game, story, kept, now));
                leftovers::retire(game, made.ped, now);
                own.last_change = Some(now);
                tracing::info!("look: the player is the story character again");
            }
        }
        None => tracing::warn!(
            "look: the story character is gone; the player keeps model {:016X}",
            made.model
        ),
    }
}

/// Once a second: the player is still the made person, or is made it again.
fn keep(game: &Game, own: &mut Own, now: Instant) {
    let Some(made) = own.made.clone() else {
        return;
    };
    if own
        .kept
        .is_some_and(|kept| now.saturating_duration_since(kept) < KEEP_EVERY)
    {
        return;
    }
    own.kept = Some(now);
    let player = game.ped().as_ref().and_then(guid);
    match keeping(player, made.ped, game.valid(made.ped)) {
        Keeping::Fine => {}
        Keeping::MoveBack => {
            tracing::info!(
                "look: the game gave the player another ped ({}); moving them back into the \
                 made person",
                player.map_or("none".to_owned(), |ped| format!("{ped:032X}"))
            );
            if change_player_ped(game, own, made.ped)
                && let Some(player) = player.filter(|player| Some(*player) == own.story)
            {
                hide(game, player, true);
            }
        }
        Keeping::Remake => {
            tracing::info!("look: the made person is gone from the game; making it again");
            own.made = None;
            own.stage = Stage::Waiting(Wanted {
                token: NO_TOKEN,
                model: made.model,
                pieces: made.pieces,
                variants: made.variants,
                height: made.height,
            });
        }
    }
}

/// Leaving the server for another (a switch): a look under way is given up (a person being made
/// or dressed is deleted), and the player is the story character again.
pub(super) fn leave(game: &Game, now: Instant) {
    let mut own = OWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let player = game.ped().as_ref().and_then(guid);
    let under_way = match std::mem::replace(&mut own.stage, Stage::Idle) {
        Stage::Making(_, body) => body.live(),
        Stage::Dressing(_, ped) => Some(ped),
        _ => None,
    };
    if let Some(ped) = under_way.filter(|ped| Some(*ped) != player) {
        game.delete(ped);
    }
    back_to_story(game, &mut own, now);
    (own.made, own.story, own.kept) = (None, None, None);
}

/// Whether a look of a server is still on the player, or one is being made.
pub(super) fn holds() -> bool {
    let own = OWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    own.made.is_some() || !matches!(own.stage, Stage::Idle)
}

/// Whether the player's own look is being made (waiting to start, its ped made or dressed).
pub(crate) fn busy() -> bool {
    let own = OWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    !matches!(own.stage, Stage::Idle)
}

/// How many times the player was moved into another ped for the server's look (made, cleared,
/// kept): a new body the server ordered.
pub(crate) fn body_changes() -> u64 {
    OWN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .body_changes
}

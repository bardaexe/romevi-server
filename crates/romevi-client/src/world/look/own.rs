// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Becoming a look: the game's own model change does nothing here, so a ped of the look's model
//! is made where the player stands, dressed, and the player is moved into it
//! (`CHANGE_PLAYER_PED`); it is put at the old ped's place and heading. The story character is
//! hidden and frozen where it was (not deleted), a ped of an earlier look is deleted. Changes
//! of the ped are at least [`MIN_BETWEEN_CHANGES`] apart; the newest order wins. Then the server
//! hears `look.made`.
//!
//! A look of the same model and height with other pieces is changed on the player's ped as they
//! stand ([`super::own_change`]): no new ped, no wait, and a newer order waits for it. A change
//! that did not take is made anew, as above.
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
use super::own_change::{After, Plan, Step};
use super::{leftovers, own_change, vitals};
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
    /// Being put on the player's ped, the made one, in place.
    Changing(Wanted, u128),
}

/// The look made, its ped, and whether the ped is known to wear it (not after a change in place
/// that did not take).
#[derive(Clone, Debug)]
struct Made {
    ped: u128,
    look: Wanted,
    known: bool,
}

/// The token of a look made again by the framework itself (no script waits for it).
pub(super) const NO_TOKEN: u32 = 0;

struct Own {
    stage: Stage,
    /// The newest order, waiting for a change in place to end.
    next: Option<Wanted>,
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
    next: None,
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
        model: made.look.model,
        pieces: made.look.pieces.clone(),
        variants: made.look.variants.clone(),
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

pub(super) fn guid(value: &Value) -> Option<u128> {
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
        Stage::Waiting(wanted) => start(game, &mut own, wanted, now),
        Stage::Making(wanted, body) => making(game, wanted, body, now),
        Stage::Dressing(wanted, ped) => dressing(game, &mut own, wanted, ped, now),
        Stage::Changing(wanted, ped) => changing(game, &mut own, wanted, ped),
    };
}

/// A look waiting: changed on the player in place when it can be (tried each frame it waits),
/// else made once the last change of the ped is long enough ago; model 0 is the story character.
fn start(game: &Game, own: &mut Own, wanted: Wanted, now: Instant) -> Stage {
    if let Some(ped) = in_place(game, own, &wanted) {
        return Stage::Changing(wanted, ped);
    }
    if !may_change(now, own.last_change) {
        return Stage::Waiting(wanted);
    }
    if wanted.model == 0 {
        back_to_story(game, own, now);
        answer_unless_own(wanted.token, true, Vec::new());
        return Stage::Idle;
    }
    tracing::info!(
        "look: making the player model {:016X} with {} pieces (order {})",
        wanted.model,
        wanted.pieces.len(),
        wanted.token
    );
    let model = wanted.model;
    Stage::Making(wanted, Body::loading(model))
}

/// The made ped, when `wanted` is changed on it in place and the change started.
fn in_place(game: &Game, own: &Own, wanted: &Wanted) -> Option<u128> {
    let made = own.made.as_ref()?;
    let player_is_made = own_change::is_player(game, made.ped);
    let plan = own_change::plan(Some(&made.look), made.known, player_is_made, wanted);
    let started = plan == Plan::InPlace && own_change::begin(game, made.ped, &made.look, wanted);
    started.then_some(made.ped)
}

/// One frame of a change in place on the player's `ped`: once it took the order is made; else
/// it is made anew, or gives way to a newer order.
fn changing(game: &Game, own: &mut Own, wanted: Wanted, ped: u128) -> Stage {
    let dressed = match own_change::step(game, ped, &wanted) {
        Step::Busy => return Stage::Changing(wanted, ped),
        Step::Done(dressed) => Some(dressed),
        Step::Failed => None,
    };
    let next = own.next.take();
    match (
        own_change::after_change(dressed.is_some(), next.is_some()),
        dressed,
        next,
    ) {
        (After::Made, Some(dressed), next) => {
            own_change::took(
                own.made.as_mut().map(|made| &mut made.look),
                wanted,
                &dressed,
            );
            next.map_or(Stage::Idle, Stage::Waiting)
        }
        (After::GiveWay, _, Some(next)) => {
            did_not_take(own, wanted.token);
            answer_unless_own(wanted.token, false, Vec::new());
            Stage::Waiting(next)
        }
        _ => {
            did_not_take(own, wanted.token);
            Stage::Waiting(wanted)
        }
    }
}

/// A change in place that did not take: what the player wears is not known, so the next look
/// is made anew.
fn did_not_take(own: &mut Own, token: u32) {
    tracing::info!("look: the change in place did not take; made anew (order {token})");
    if let Some(made) = own.made.as_mut() {
        made.known = false;
    }
}

/// A newer look to become: what was under way for an older one is dropped and answered. A body
/// still being created is followed until it comes, then deleted (`leftovers`). A change in place
/// is let end; the newer look waits for it.
fn replace(game: &Game, own: &mut Own, wanted: Wanted, now: Instant) {
    let token = if matches!(own.stage, Stage::Changing(..)) {
        let Some(old) = own.next.replace(wanted) else {
            return;
        };
        old.token
    } else {
        match std::mem::replace(&mut own.stage, Stage::Waiting(wanted)) {
            Stage::Idle => return,
            Stage::Waiting(old) | Stage::Changing(old, _) => old.token,
            Stage::Making(old, body) => {
                leftovers::abandon(game, body, now);
                old.token
            }
            Stage::Dressing(old, ped) => {
                leftovers::retire(game, ped, now);
                old.token
            }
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
    let token = wanted.token;
    own.made = Some(Made {
        ped,
        look: wanted,
        known: true,
    });
    if token != NO_TOKEN {
        answer_made(token, dressed.told(), heightless);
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
            made.look.model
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
                ..made.look
            });
        }
    }
}

/// Leaving the server for another (a switch): a look under way is given up (a person being made
/// or dressed is deleted; a change in place deletes nothing), and the player is the story
/// character again.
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
    own.next = None;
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

/// Whether the player's own look is being made (waiting to start, its ped made or dressed, or
/// changed in place).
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

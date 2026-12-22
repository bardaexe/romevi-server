// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commits dc54648c and 7f158665:
// `mods/sixm/src/roll.rs` (`State`, `tick`, `stop`, `let_go`, `State::ready`, `start`, `AGAIN`,
// `READY_FOR`). Changed by the ROME VI contributors, 2026: a press of Jump while aiming is the
// one way in; a roll let go keeps its pose here until it is over; the clock is passed in; split
// into steps.

//! One frame of the combat roll: a roll under way goes on, is let go or ends; with none, a press
//! of Jump while aiming starts one, or queues the next while one ends.

use std::time::{Duration, Instant};

use romevi_game::pose::target::Target;
use romevi_game::roll::Remembered;
use romevi_game::roll::glide::Owed;
use romevi_game::roll::keys::SECONDS;
use romevi_session::action;
use serde_json::Value;

use crate::game::Game;
use crate::game::local::Reading;

use super::going::{self, Going};
use super::{body, game};

/// After a roll ends, the next waits this long.
const AGAIN: Duration = Duration::from_millis(250);
/// Whether a roll can start is asked of the body this often at most.
const READY_FOR: Duration = Duration::from_millis(500);
/// The local rig is handed to the pose hooks to learn this often.
const LEARN_EVERY: Duration = Duration::from_secs(1);

/// What the roll keeps between frames.
#[derive(Default)]
pub(super) struct State {
    pub(super) now: Option<Going>,
    ended: Option<Instant>,
    /// Whether a roll could start, for which body, asked when.
    ready: Option<(Value, Instant, bool)>,
    /// A press came too early: the next roll starts once this one is over.
    next: bool,
    owed: Owed,
    remembered: Remembered,
    learned: Option<Instant>,
    /// The local player's skeleton and what it shows this frame.
    pub(super) target: Option<(u64, Target)>,
}

/// The roll ends at once: the game has the body back.
pub(super) fn stop(state: &mut State, now: Instant) {
    if state.now.take().is_some() {
        state.ended = Some(now);
    }
}

/// One frame with the player in the world and the roll on.
pub(super) fn frame(game: &Game, state: &mut State, reading: &Reading, now: Instant) {
    if body::hooks_on()
        && state
            .learned
            .is_none_or(|at| now.saturating_duration_since(at) >= LEARN_EVERY)
    {
        state.learned = Some(now);
        body::learn(game, &reading.ped);
    }
    if state.now.as_ref().is_some_and(|going| !going.released) {
        rolling(game, state, reading, now);
    }
    show(state, now);
    if state.now.as_ref().is_none_or(|going| going.released)
        && reading.flags & action::IN_VEHICLE == 0
    {
        waiting(game, state, reading, now);
    }
}

/// A roll under way, one frame: it goes on, is let go (the pose goes back to the game's own) or
/// ends at once.
fn rolling(game: &Game, state: &mut State, reading: &Reading, now: Instant) {
    let Some(going) = state.now.as_mut() else {
        return;
    };
    if going.ped == reading.ped && going::go_on(game, going, reading, now) {
        return;
    }
    let t = going.seconds(now);
    tracing::info!(
        "combat roll: ended after {t:.2} s, glide {}",
        going.stopped.unwrap_or("to the end")
    );
    if going.ped != reading.ped || t >= SECONDS || going.cut_short(reading) {
        stop(state, now);
        return;
    }
    going.released = true;
    going.rolled.tumble.let_go(t);
    state.ended = Some(now);
}

/// What the roll's pose shows this frame; the roll is over once it shows nothing.
fn show(state: &mut State, now: Instant) {
    let Some(going) = state.now.as_mut() else {
        return;
    };
    match going.rolled.target(going.seconds(now)) {
        Some(target) => state.target = Some((going.rolled.skeleton, target)),
        // A roll let go has its end already; one whose body had no shape ends now.
        None => {
            let released = going.released;
            state.now = None;
            if !released {
                state.ended = Some(now);
            }
        }
    }
}

/// Whether a roll could start for this body: asked again at most every [`READY_FOR`].
fn ready(game: &Game, state: &mut State, reading: &Reading, now: Instant) -> bool {
    let fresh = |(ped, at, _): &&(Value, Instant, bool)| {
        *ped == reading.ped && now.saturating_duration_since(*at) < READY_FOR
    };
    if let Some((_, _, ready)) = state.ready.as_ref().filter(fresh) {
        return *ready;
    }
    let ready = body::begin(game, reading, 0.0, &mut state.remembered).is_ok();
    state.ready = Some((reading.ped.clone(), now, ready));
    ready
}

/// No roll under way: a press while aiming starts one.
fn waiting(game: &Game, state: &mut State, reading: &Reading, now: Instant) {
    let aiming = game::aiming(game);
    let pressed = aiming && game::jump_pressed(game);
    let busy = state.now.is_some()
        || state
            .ended
            .is_some_and(|at| now.saturating_duration_since(at) < AGAIN);
    if busy {
        // Too early for the next roll: it starts once this one is over. Jump is kept only for a
        // roll that can start.
        if pressed && ready(game, state, reading, now) {
            state.next = true;
            state.owed.took(now);
            game::block(game, &[game::JUMP]);
        }
        return;
    }
    let asked = std::mem::take(&mut state.next) || pressed;
    let started = asked && aiming && start(game, state, reading, now);
    if started {
        // Jump is kept from the game only for the roll that starts now.
        game::block(game, &[game::JUMP]);
    }
    if state.owed.settle(started, now) && game::jump(game, &reading.ped) {
        tracing::info!("combat roll: refused, so the jump kept for it is given back");
    }
}

/// Start a roll; whether it started.
fn start(game: &Game, state: &mut State, reading: &Reading, now: Instant) -> bool {
    match going::start(game, reading, &mut state.remembered, now) {
        Ok(going) => {
            tracing::info!("combat roll: started");
            state.now = Some(going);
            true
        }
        Err(why) => {
            state.ready = Some((reading.ped.clone(), now, false));
            tracing::info!("combat roll: not now: {why}");
            false
        }
    }
}

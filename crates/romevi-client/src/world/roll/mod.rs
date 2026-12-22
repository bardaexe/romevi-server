// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commits dc54648c and 7f158665:
// `mods/sixm/src/roll.rs` (`tick`, `held_aim`, `clear`). Changed by the ROME VI contributors,
// 2026: only while the server's `combat_roll` game system is on; Jump while aiming is the one way
// in (no key of its own); the pose is handed to the body poses' step as the local player's own
// target; the clock is read once a frame and passed in; no console command.

//! The combat roll: while the server's `combat_roll` game system is on (it is off by default), a
//! player who presses Jump while aiming rolls: a short glide along the way they move (or face),
//! their body tumbling over, the aim held where it was.
//!
//! - [`step`]: one frame: a roll goes on, ends, or a press starts one.
//! - [`going`]: a roll under way: the glide, its stops, the actions kept from the game (its speed,
//!   its way and where it stops are `romevi_game::roll::glide`'s).
//! - [`body`]: the local player's skeleton read and its pose handed on.
//! - [`game`]: what is asked of the game and told to it.
//!
//! The pose needs the pose hooks at work (the server's `body_poses`, on by default) and the
//! player's rig learned: until then Jump stays a jump. It is shown through the body poses' step
//! (`crate::world::body_poses`), so the others see it with the rest of the player's pose. A
//! press while a roll ends starts the next one; if that one is refused, the jump is given back.

mod body;
mod game;
mod going;
mod step;
#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use romevi_game::pose::target::Target;
use romevi_game::roll::keys::SECONDS;

use crate::game::Game;
use crate::game::local::Reading;
use step::State;

/// The game system that turns the roll on.
pub(crate) const SYSTEM: &str = "combat_roll";

/// What the roll keeps between frames.
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// An aimed roll holds the aim up for the others.
static HOLDS_AIM: AtomicBool = AtomicBool::new(false);

/// The local player's skeleton and what the roll shows on it this frame: the body poses' step
/// gives it to the pose hooks with the stand-ins' poses.
pub(crate) fn target() -> Option<(u64, Target)> {
    STATE.lock().ok()?.as_ref()?.target.clone()
}

/// Whether a roll holds the player's aim: the others go on seeing them aim.
pub(crate) fn holds_aim() -> bool {
    HOLDS_AIM.load(Ordering::Relaxed)
}

/// The session ended: no roll goes on.
pub(crate) fn clear() {
    if let Ok(mut state) = STATE.lock() {
        *state = None;
    }
    HOLDS_AIM.store(false, Ordering::Relaxed);
}

/// Once a frame, before the body poses' step. `in_world`: the player is in the server's world.
pub(crate) fn tick(game: &Game, in_world: bool, reading: Option<&Reading>) {
    let on = in_world
        && crate::platform::features::current().is_some_and(|features| features.system(SYSTEM));
    let Ok(mut state) = STATE.lock() else { return };
    let state = state.get_or_insert_default();
    state.target = None;
    let now = Instant::now();
    match reading.filter(|_| on) {
        Some(reading) => step::frame(game, state, reading, now),
        None => step::stop(state, now),
    }
    let aiming = state
        .now
        .as_ref()
        .is_some_and(|going| !going.released && going.seconds(now) < going::AIM_AGAIN * SECONDS);
    HOLDS_AIM.store(aiming, Ordering::Relaxed);
}

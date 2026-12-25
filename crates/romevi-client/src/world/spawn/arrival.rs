// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The first spawn of a session arrives: held still on the spawn until the ground around the
//! player reads as loaded (`super::trip::Trip::arrive`), so the player never stands somewhere
//! else first or falls through the map. A later spawn (a respawn) far from where the player is
//! ([`super::trip::far`]) arrives the same way, without the loading screen or a fade.
//!
//! - **Under the loading screen**: the join's spawn while the game's loading screen is still held
//!   (`crate::platform::join::loading`). Its answer to the server waits until the screen came
//!   down, so what resources do on spawn happens in view.
//! - **Under a fade**: a first spawn after the loading screen came down (a spawn a resource held,
//!   or a game that reconnected): the screen goes black (`_INITIATE_SCREEN_FADE_OUT`, as the
//!   game's own scripts call it) until it lands, then fades back.
//!
//! A respawn near where the player is is placed at once; without the join hold
//! (`ROMEVI_JOIN_HOLD=0`) every spawn is. The fade is the framework's own request: it never goes
//! through resources' fade bookkeeping, and it never outlives its spawn ([`clear`], leaving the
//! world).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;

use crate::game::{Game, native};
use crate::platform::join;

use super::orders::DONE;
use super::trip;

/// The owner the framework's arrival fade is asked and taken back under: the name hash of
/// `romevi_join_arrival`, no script's.
pub(super) const FADE_OWNER: u32 = 0x998B_CA17;
/// The kind every fade of the game's own scripts asks for (`docs/design/NATIVES-TRACED.md`,
/// "Blips, fades and passing through").
const FADE_KIND: i64 = 21;
/// How long the screen takes to go black, in milliseconds: at once, as the arrival begins.
const FADE_OUT_MS: i64 = 0;
/// How long the screen takes to come back once landed, in milliseconds.
const FADE_IN_MS: i64 = 500;

/// How a spawn arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    /// Placed at once.
    Plain,
    /// Held until landed, under the game's loading screen.
    UnderScreen,
    /// Held until landed, under the framework's fade.
    UnderFade,
}

/// A spawn arriving: its token, answered once it landed, and whether the screen is faded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Arrival {
    pub token: String,
    pub fade: bool,
}

/// A spawn arrived in this session (since [`clear`]): later spawns are respawns.
static FIRST_DONE: AtomicBool = AtomicBool::new(false);
/// The join's spawn was placed, and it landed (this game run).
static PLACED: AtomicBool = AtomicBool::new(false);
static LANDED: AtomicBool = AtomicBool::new(false);
/// The framework's fade is up.
static FADED: AtomicBool = AtomicBool::new(false);
/// The session ended with the fade up: it is taken back on the next frame.
static REVOKE: AtomicBool = AtomicBool::new(false);
/// Answers kept until the player sees the world.
static KEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// How the next spawn arrives.
pub(super) fn how() -> How {
    if !join::enabled() || FIRST_DONE.load(Ordering::Acquire) {
        How::Plain
    } else if join::loading() {
        How::UnderScreen
    } else {
        How::UnderFade
    }
}

/// Whether a spawn to `to` is held until its ground is loaded, as it arrives `how`: a first
/// spawn always; a respawn when `hold` (the join hold runs) and the player is far from `to`, or
/// where they are (`from`) is not known.
pub(super) fn held(how: How, hold: bool, from: Option<[f32; 3]>, to: [f32; 3]) -> bool {
    how != How::Plain || (hold && from.is_none_or(|from| trip::far(from, to)))
}

/// Whether a spawn that arrives `how` turns the screen black until it lands: only a first spawn
/// after the loading screen came down; a held respawn shows the player held on the spawn.
pub(super) fn fades(how: How) -> bool {
    how == How::UnderFade
}

/// Whether the join's spawn is placed.
pub(crate) fn placed() -> bool {
    PLACED.load(Ordering::Acquire)
}

/// Whether the join's spawn landed.
pub(crate) fn landed() -> bool {
    LANDED.load(Ordering::Acquire)
}

/// Turn the screen black for an arrival.
pub(super) fn fade_out(game: &Game) {
    let args = [
        json!(FADE_OWNER),
        json!(FADE_OUT_MS),
        json!(0),
        json!(0),
        json!(0),
        json!(false),
        json!(0),
        json!(FADE_KIND),
    ];
    if game.run(native!("_INITIATE_SCREEN_FADE_OUT"), &args) {
        FADED.store(true, Ordering::Release);
    }
}

/// Bring the screen back, if the arrival's fade is up.
pub(super) fn fade_in(game: &Game) {
    if !FADED.swap(false, Ordering::AcqRel) {
        return;
    }
    let args = [json!(FADE_OWNER), json!(FADE_IN_MS), json!(FADE_KIND)];
    game.run(native!("_REVOKE_SCREEN_FADE_OUT"), &args);
}

/// A spawn was placed at once: later spawns of this session are respawns.
pub(super) fn placed_at_once() {
    FIRST_DONE.store(true, Ordering::Release);
}

/// The arrival is placed: later spawns of this session are respawns.
pub(super) fn begun() {
    FIRST_DONE.store(true, Ordering::Release);
    PLACED.store(true, Ordering::Release);
}

/// The arrival ended (landed, or let go where it is): the fade lifted, and its answer sent, or
/// kept while the loading screen is up.
pub(super) fn ended(game: &Game, arrival: Arrival) {
    if arrival.fade {
        fade_in(game);
    }
    LANDED.store(true, Ordering::Release);
    if join::loading() {
        if let Ok(mut kept) = KEPT.lock() {
            kept.push(arrival.token);
        }
    } else if let Ok(mut done) = DONE.lock() {
        done.push(arrival.token);
    }
}

/// Once a frame, before the orders: a fade the ended session left is taken back, and kept
/// answers go once the player sees the world.
pub(super) fn tick(game: &Game) {
    if REVOKE.swap(false, Ordering::AcqRel) {
        fade_in(game);
    }
    if join::loading() {
        return;
    }
    let kept = KEPT
        .lock()
        .map(|mut kept| std::mem::take(&mut *kept))
        .unwrap_or_default();
    if !kept.is_empty()
        && let Ok(mut done) = DONE.lock()
    {
        tracing::info!("join: the player sees the world; the spawn is answered");
        done.extend(kept);
    }
}

/// Whether the arrival's fade is up.
pub(super) fn faded() -> bool {
    FADED.load(Ordering::Acquire)
}

/// Leaving the server for another (a switch), after the fade was lifted: every one of the
/// arrival's six facts starts over, so the next server's first spawn is a join's (the join's
/// spawn placed and landed again, for the switch's hold).
pub(super) fn reset() {
    for fact in [&FIRST_DONE, &PLACED, &LANDED, &FADED, &REVOKE] {
        fact.store(false, Ordering::Release);
    }
    if let Ok(mut kept) = KEPT.lock() {
        kept.clear();
    }
}

/// The session ended (any thread): the next spawn is a session's first again, kept answers are
/// void, and a fade still up is taken back on the next frame.
pub(super) fn clear() {
    FIRST_DONE.store(false, Ordering::Release);
    if let Ok(mut kept) = KEPT.lock() {
        kept.clear();
    }
    if FADED.load(Ordering::Acquire) {
        REVOKE.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::trip::NEAR;

    /// Where the player died, and where they come back.
    const FROM: [f32; 3] = [100.0, 200.0, 30.0];

    /// `distance` metres east of [`FROM`].
    fn east(distance: f32) -> [f32; 3] {
        [FROM[0] + distance, FROM[1], FROM[2]]
    }

    #[test]
    fn a_first_spawn_is_always_held() {
        for how in [How::UnderScreen, How::UnderFade] {
            assert!(held(how, true, Some(FROM), FROM));
            assert!(held(how, true, None, east(NEAR)));
        }
    }

    #[test]
    fn a_respawn_is_held_only_when_it_is_far() {
        assert!(!held(How::Plain, true, Some(FROM), east(NEAR - 1.0)));
        assert!(held(How::Plain, true, Some(FROM), east(NEAR)));
        assert!(held(How::Plain, true, Some(FROM), east(NEAR * 10.0)));
    }

    #[test]
    fn only_a_first_spawn_after_the_loading_screen_fades() {
        assert!(held(How::Plain, true, Some(FROM), east(NEAR)));
        assert!(!fades(How::Plain), "a held respawn");
        assert!(!fades(How::UnderScreen));
        assert!(fades(How::UnderFade));
    }

    #[test]
    fn a_respawn_from_an_unknown_place_is_held() {
        assert!(held(How::Plain, true, None, FROM));
        assert!(held(How::Plain, true, Some([f32::NAN, 0.0, 0.0]), FROM));
    }

    #[test]
    fn without_the_join_hold_a_respawn_is_placed_at_once() {
        assert!(!held(How::Plain, false, Some(FROM), east(NEAR * 10.0)));
        assert!(!held(How::Plain, false, None, FROM));
    }

    #[test]
    fn the_fade_owner_is_the_framework_s_name_hash() {
        assert_eq!(
            romevi_game::ui::list_menu::joaat("romevi_join_arrival"),
            FADE_OWNER
        );
    }
}

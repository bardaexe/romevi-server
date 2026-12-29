// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The first spawn of a session arrives: held still on the spawn until the ground around the
//! player reads as loaded (`super::trip::Trip::arrive`), so the player never stands somewhere
//! else first or falls through the map. So does a later spawn (a respawn) far from where the
//! player is ([`super::trip::far`]): its ground is most likely not loaded either.
//!
//! - **Under the loading screen**: the join's spawn while the game's loading screen is still held
//!   (`crate::platform::join::loading`). Its answer to the server waits until the screen came
//!   down, so what resources do on spawn happens in view.
//! - **Under the sky**: a first spawn after the loading screen came down (the game reconnected, or the
//!   spawn came late), far from where the player is: the camera pulls out and the game's loading screen
//!   is up until it lands, as on a join (`crate::world::sky`). Under a way over the sky that is up
//!   already, a near one arrives held as well: its frame waits for the landing.
//! - **Under a fade**: a far respawn: the screen goes black
//!   (`_INITIATE_SCREEN_FADE_OUT`, as the game's own scripts call it) until it lands, then fades
//!   back.
//!
//! Any other spawn near the player is placed at once, a first one too: a game that got its connection
//! back is put where it stands, and the player sees nothing of it, unless that is in mid-air; without the join hold
//! (`ROMEVI_JOIN_HOLD=0`) every spawn is. The fade is the framework's own request: it never goes
//! through resources' fade bookkeeping, and it never outlives its spawn ([`clear`], leaving the
//! world).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;

use crate::game::{Game, native};
use crate::platform::join;

use super::footing::Search;
use super::orders::DONE;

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
    /// Held until landed, under the way over the sky.
    UnderSky,
    /// Held until landed, under the framework's fade.
    UnderFade,
}

/// A spawn arriving: its token, answered once it landed, and whether the screen is faded.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Arrival {
    pub token: String,
    pub fade: bool,
    /// Which way the player faces, in radians.
    pub heading: f32,
    /// What is under the place is looked for before the body is let go ([`super::footing`]).
    pub footing: Option<Search>,
}

/// A spawn arrived in this session (since [`clear`]): later spawns are respawns.
static FIRST_DONE: AtomicBool = AtomicBool::new(false);
/// The join's spawn was placed, and it landed (this game run).
static PLACED: AtomicBool = AtomicBool::new(false);
static LANDED: AtomicBool = AtomicBool::new(false);
/// The game got its seat back: until its next spawn is placed, that is where the player was.
static BACK: AtomicBool = AtomicBool::new(false);
/// The framework's fade is up.
static FADED: AtomicBool = AtomicBool::new(false);
/// The session ended with the fade up: it is taken back on the next frame.
static REVOKE: AtomicBool = AtomicBool::new(false);
/// Answers kept until the player sees the world.
static KEPT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The game is back on the server after its connection was lost: on its old seat (`same`), so that its
/// next spawn puts the player where they were, or as a new player. From any thread.
pub(crate) fn came_back(same: bool) {
    BACK.store(same, Ordering::Release);
}

/// Whether the next spawn is the first after the game got its seat back.
pub(super) fn is_back() -> bool {
    BACK.load(Ordering::Acquire)
}

/// How the next spawn arrives; `far`: its place is far from where the player is, or in mid-air.
pub(super) fn how(far: bool) -> How {
    let first = !FIRST_DONE.load(Ordering::Acquire);
    arrives(Facts {
        hold: join::enabled(),
        first,
        loading: join::loading(),
        covered: join::covered(),
        far,
    })
}

/// What [`arrives`] goes by.
#[derive(Clone, Copy, Debug)]
struct Facts {
    /// Arrivals are held at all.
    hold: bool,
    /// This is the session's first spawn.
    first: bool,
    /// The loading screen the game started with is up.
    loading: bool,
    /// A way over the sky covers the world: a join's, a switch's, or that of a lost connection.
    covered: bool,
    /// Its place is far from where the player is.
    far: bool,
}

/// [`how`]'s rule.
fn arrives(facts: Facts) -> How {
    match facts {
        Facts { hold: false, .. } => How::Plain,
        Facts {
            first: true,
            loading: true,
            ..
        } => How::UnderScreen,
        Facts {
            first: true,
            covered,
            far,
            ..
        } if covered || far => How::UnderSky,
        Facts {
            first: false,
            far: true,
            ..
        } => How::UnderFade,
        _ => How::Plain,
    }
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
    came_back(false);
    FIRST_DONE.store(true, Ordering::Release);
}

/// The arrival is placed: later spawns of this session are respawns.
pub(super) fn begun() {
    came_back(false);
    FIRST_DONE.store(true, Ordering::Release);
    LANDED.store(false, Ordering::Release);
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
/// arrival's seven facts starts over, so the next server's first spawn is a join's (the join's
/// spawn placed and landed again, for the switch's hold).
pub(super) fn reset() {
    for fact in [&FIRST_DONE, &PLACED, &LANDED, &BACK, &FADED, &REVOKE] {
        fact.store(false, Ordering::Release);
    }
    if let Ok(mut kept) = KEPT.lock() {
        kept.clear();
    }
}

/// The session ended or got its connection back (any thread): the next spawn is a session's first again, a
/// hold that is armed anew waits for it, kept answers are
/// void, and a fade still up is taken back on the next frame.
pub(super) fn clear() {
    for fact in [&FIRST_DONE, &PLACED, &LANDED] {
        fact.store(false, Ordering::Release);
    }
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

    #[test]
    fn a_join_s_spawn_and_a_far_respawn_are_held_and_a_near_one_is_placed_at_once() {
        let first = Facts {
            hold: true,
            first: true,
            loading: false,
            covered: false,
            far: true,
        };
        for far in [true, false] {
            let loading = Facts {
                loading: true,
                far,
                ..first
            };
            assert_eq!(arrives(loading), How::UnderScreen);
            let covered = Facts {
                covered: true,
                far,
                ..first
            };
            assert_eq!(arrives(covered), How::UnderSky);
        }
        let respawn = Facts {
            first: false,
            ..first
        };
        assert_eq!(arrives(respawn), How::UnderFade);
        let near = Facts {
            far: false,
            ..respawn
        };
        assert_eq!(arrives(near), How::Plain);
        // Without the join hold every spawn is placed at once.
        for facts in [first, respawn, near] {
            let hold = false;
            assert_eq!(arrives(Facts { hold, ..facts }), How::Plain);
        }
    }

    #[test]
    fn a_player_who_got_the_connection_back_never_sees_a_black_screen() {
        let back = Facts {
            hold: true,
            first: true,
            loading: false,
            covered: false,
            far: false,
        };
        assert_eq!(
            arrives(back),
            How::Plain,
            "where they stand: nothing to see"
        );
        let elsewhere = Facts { far: true, ..back };
        assert_eq!(arrives(elsewhere), How::UnderSky);
    }

    #[test]
    fn the_fade_owner_is_the_framework_s_name_hash() {
        assert_eq!(
            romevi_game::ui::list_menu::joaat("romevi_join_arrival"),
            FADE_OWNER
        );
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's UI movies that follow a game system: `game_hud` off takes the game's HUD movie off
//! the screen whole, `minimap` off its minimap ([`romevi_game::screens`]). Checked every
//! [`SCREENS_EVERY`]: a movie the game makes later is taken off too. On again (or once the
//! session has ended), the movies are put back where they were. Each movie name is logged once
//! when first seen, which lists what later systems could hide.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::screens::{self, Aside, Missing};
use romevi_session::features::Features;

use crate::game::Game;

/// How often the movies are checked.
pub(super) const SCREENS_EVERY: Duration = Duration::from_secs(1);

/// Each system of this step and the movie name it takes off.
pub(super) const SCREENS: [(&str, &str); 2] = [("game_hud", "hud"), ("minimap", "minimap")];

/// What one check does for a system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Take its movies off (and any the game made since).
    Hide,
    /// Put the ones kept aside back.
    Show,
    Nothing,
}

/// The step for a system that is `off` (none: no server's word, so on), with `aside` movies
/// kept aside.
pub(super) fn step(off: bool, aside: usize) -> Step {
    match (off, aside) {
        (true, _) => Step::Hide,
        (false, 0) => Step::Nothing,
        (false, _) => Step::Show,
    }
}

struct Screens {
    at: Option<Instant>,
    /// Per [`SCREENS`] entry: the movies kept aside, and the last failure logged.
    aside: [Vec<Aside>; SCREENS.len()],
    failed: [Option<Missing>; SCREENS.len()],
    /// The movie names logged so far.
    seen: Vec<String>,
}

static STATE: Mutex<Screens> = Mutex::new(Screens {
    at: None,
    aside: [Vec::new(), Vec::new()],
    failed: [None; SCREENS.len()],
    seen: Vec::new(),
});

/// Once a frame: every [`SCREENS_EVERY`], each movie as its system says. `features`: none
/// outside free roam or a session, where every movie is given back.
pub(super) fn tick(game: &Game, features: Option<&Features>, now: Instant) {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    if state
        .at
        .is_some_and(|at| now.saturating_duration_since(at) < SCREENS_EVERY)
    {
        return;
    }
    let idle = features.is_none() && state.aside.iter().all(Vec::is_empty);
    if idle {
        return;
    }
    state.at = Some(now);
    if features.is_some() {
        log_names(game, &mut state);
    }
    for (index, (system, movie)) in SCREENS.into_iter().enumerate() {
        let off = features.is_some_and(|features| !features.system(system));
        let outcome = match step(off, state.aside[index].len()) {
            Step::Nothing => continue,
            // SAFETY: the systems' step runs once a frame on the game's main thread, inside the
            // framework's script scope (`frame/schedule.rs`).
            Step::Hide => unsafe { screens::hide(game.image(), movie) }.map(|taken| {
                if !taken.is_empty() {
                    tracing::info!("systems: screens: {movie} taken off ({system} off)");
                }
                state.aside[index].extend(taken);
            }),
            // SAFETY: as above.
            Step::Show => {
                unsafe { screens::show(game.image(), movie, &state.aside[index]) }.map(|left| {
                    tracing::info!("systems: screens: {movie} given back to the game");
                    state.aside[index] = left;
                })
            }
        };
        let failed = outcome.err();
        if failed.is_some() && failed != state.failed[index] {
            let why = failed
                .map(|missing| missing.to_string())
                .unwrap_or_default();
            tracing::warn!("systems: screens: {movie} left alone: {why}");
        }
        state.failed[index] = failed;
    }
}

/// Leaving the server for another: every movie is put back at once, not at the next check. One the
/// game does not take back now stays kept aside, and [`tick`] without features tries again.
pub(super) fn leave(game: &Game, now: Instant) {
    if let Ok(mut state) = STATE.lock() {
        state.at = None;
    }
    tick(game, None, now);
}

/// Whether a movie is still kept off the screen.
pub(super) fn holds() -> bool {
    STATE
        .lock()
        .is_ok_and(|state| state.aside.iter().any(|movies| !movies.is_empty()))
}

/// Log each movie name the first time it is seen.
fn log_names(game: &Game, state: &mut Screens) {
    // SAFETY: as in `tick`.
    let Ok(names) = (unsafe { screens::names(game.image()) }) else {
        return;
    };
    for name in names {
        if !state.seen.contains(&name) {
            tracing::info!("screens: the game draws \"{name}\"");
            state.seen.push(name);
        }
    }
}

/// The movie names the game draws now, for the log.
pub(super) fn names(game: &Game) -> Vec<String> {
    // SAFETY: as in `tick`.
    unsafe { screens::names(game.image()) }.unwrap_or_default()
}

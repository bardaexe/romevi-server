// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `death_filter` off, or the whole `death_system` off (both are on by default, and the game's
//! own look shows), keeps the game's death look off the screen: while the local
//! player is dead, and for [`DEATH_FILTER_TAIL`] after, every frame each running effect of the
//! death look is stopped ([`romevi_game::effects`]). Which effects those are is still to confirm
//! in the game; at each death the running effects are logged once, so the table can be put
//! right.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::effects::{self, Effect};
use romevi_session::features::Features;

use crate::game::{Game, native};

/// The system's name.
pub(super) const SYSTEM: &str = "death_filter";
/// The whole of the game's death screen and the server's respawn after it.
pub(super) const DEATH_SYSTEM: &str = "death_system";
/// After the player lives again, the look is still stopped this long (the game fades it out).
pub(super) const DEATH_FILTER_TAIL: Duration = Duration::from_secs(5);

/// Whether the look is stopped now: the system off, and the player dead or dead within the
/// tail (`last_dead`).
pub(super) fn stopping(off: bool, dead: bool, last_dead: Option<Instant>, now: Instant) -> bool {
    off && (dead
        || last_dead.is_some_and(|at| now.saturating_duration_since(at) < DEATH_FILTER_TAIL))
}

/// Whether the part `system` of the game's death screen shows: `death_system` on, and its own.
pub(super) fn shows(features: &Features, system: &str) -> bool {
    features.system(DEATH_SYSTEM) && features.system(system)
}

struct Death {
    /// When the player was last seen dead.
    last_dead: Option<Instant>,
    /// This death's effects are logged.
    logged: bool,
}

static DEATH: Mutex<Death> = Mutex::new(Death {
    last_dead: None,
    logged: false,
});

/// Once a frame in free roam.
pub(super) fn tick(game: &Game, features: &Features, now: Instant) {
    let Ok(mut death) = DEATH.lock() else {
        return;
    };
    let dead = game
        .ped()
        .is_some_and(|ped| game.bool(native!("IS_ENTITY_DEAD"), &[ped]));
    if dead {
        death.last_dead = Some(now);
        if !death.logged {
            death.logged = true;
            tracing::info!(
                "systems: death: effects running: {}",
                listed(&effects::running(game.image()))
            );
            super::log_shown(game);
        }
    } else {
        death.logged = false;
    }
    if !stopping(!shows(features, SYSTEM), dead, death.last_dead, now) {
        return;
    }
    for effect in effects::running(game.image()) {
        if effects::death_look(effect) {
            // SAFETY: the systems' step runs once a frame on the game's main thread, inside the
            // framework's script scope (`frame/schedule.rs`).
            unsafe { effects::stop(game.image(), effect) };
        }
    }
}

/// The session ended: the next server's deaths are its own.
pub(super) fn clear() {
    if let Ok(mut death) = DEATH.lock() {
        *death = Death {
            last_dead: None,
            logged: false,
        };
    }
}

/// The effects as the log lists them: `hash/group`.
pub(super) fn listed(effects: &[Effect]) -> String {
    if effects.is_empty() {
        return "none".to_owned();
    }
    effects
        .iter()
        .map(|effect| format!("{:08X}/{:X}", effect.hash, effect.group))
        .collect::<Vec<_>>()
        .join(", ")
}

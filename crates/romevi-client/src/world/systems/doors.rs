// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `story_door_locks` off (the default) opens the doors the game's story keeps locked: every
//! [`DOOR_PASS_INTERVAL`] the game's doors are walked ([`romevi_game::doors`]) and each locked
//! one opened, except the doors the server locks with the `Door` class
//! (`crate::world::objects::locked_doors`): the server wins. Turned on again, nothing is locked
//! again; the game's own scripts decide that. Each pass's count is logged when it changes.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::features::Features;

use crate::game::Game;

/// The system's name.
pub(super) const SYSTEM: &str = "story_door_locks";
/// How often the doors are walked.
pub(super) const DOOR_PASS_INTERVAL: Duration = Duration::from_secs(2);

/// Whether a pass is due: the system off, and the last pass [`DOOR_PASS_INTERVAL`] ago.
pub(super) fn due(off: bool, last: Option<Instant>, now: Instant) -> bool {
    off && last.is_none_or(|at| now.saturating_duration_since(at) >= DOOR_PASS_INTERVAL)
}

struct Doors {
    at: Option<Instant>,
    /// The last pass's counts, for the log: opened, kept for the server, doors.
    counts: Option<(usize, usize, usize)>,
    /// The map was not as expected, and the log said so.
    warned: bool,
}

static DOORS: Mutex<Doors> = Mutex::new(Doors {
    at: None,
    counts: None,
    warned: false,
});

/// Once a frame in free roam.
pub(super) fn tick(game: &Game, features: &Features, now: Instant) {
    let Ok(mut doors) = DOORS.lock() else {
        return;
    };
    if !due(!features.system(SYSTEM), doors.at, now) {
        return;
    }
    doors.at = Some(now);
    let kept = crate::world::objects::locked_doors();
    // SAFETY: the systems' step runs once a frame on the game's main thread, inside the
    // framework's script scope (`frame/schedule.rs`).
    let Some(pass) =
        (unsafe { romevi_game::doors::open(game.image(), |door| kept.contains(&door)) })
    else {
        if !doors.warned {
            tracing::warn!("systems: doors: the game's door map is not as expected; left alone");
        }
        doors.warned = true;
        return;
    };
    doors.warned = false;
    let counts = (pass.open.len(), pass.kept, pass.doors);
    if doors.counts != Some(counts) && (counts.0 > 0 || doors.counts.is_none()) {
        tracing::info!(
            "systems: doors: {} of the story's locked doors opened, {} kept locked for the server, \
             of {} doors",
            counts.0,
            counts.1,
            counts.2
        );
    }
    doors.counts = Some(counts);
}

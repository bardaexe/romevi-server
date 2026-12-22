// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `story_door_locks` off (the default) opens the doors the game's story keeps locked: every
//! [`DOOR_PASS_INTERVAL`] the game's doors are read ([`romevi_game::doors`]) and each locked one
//! is asked to open with the game's own native (`_SET_DOOR_FLAG_ENABLED`), except the doors the
//! server locks with the `Door` class (`crate::world::objects::locked_doors`): the server wins.
//! A door is asked once; one that opened and is locked again is asked again. Turned on again, or
//! outside free roam, exactly the doors asked get their lock back.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::doors::{LOCKED_FLAG, Pass};
use romevi_session::features::Features;
use serde_json::json;

use crate::game::{Game, native};

/// The system's name.
pub(super) const SYSTEM: &str = "story_door_locks";
/// How often the doors are read.
pub(super) const DOOR_PASS_INTERVAL: Duration = Duration::from_secs(2);
/// The most doors told to open or lock in one pass, so a join's hundreds do not share a frame.
pub(super) const DOORS_PER_PASS: usize = 64;

/// Whether a pass is due: the last one [`DOOR_PASS_INTERVAL`] ago.
pub(super) fn due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= DOOR_PASS_INTERVAL)
}

/// The doors asked to open, and which of them are still locked.
#[derive(Default)]
pub(super) struct Asked {
    /// Every door whose lock this game took off, or tried to.
    doors: BTreeSet<u64>,
    /// Those of them that were locked at the last pass: asked already, held by the game.
    still: BTreeSet<u64>,
}

impl Asked {
    /// The doors to open after `pass` (at most [`DOORS_PER_PASS`]).
    pub(super) fn open(&mut self, pass: &Pass) -> Vec<u64> {
        self.still.retain(|door| pass.open.contains(door));
        let open: Vec<u64> = pass
            .open
            .iter()
            .copied()
            .filter(|door| !self.still.contains(door))
            .take(DOORS_PER_PASS)
            .collect();
        self.doors.extend(&open);
        self.still.extend(&open);
        open
    }

    /// Whether a door is still to have its lock back.
    pub(super) fn any(&self) -> bool {
        !self.doors.is_empty()
    }

    /// The doors to lock again (at most [`DOORS_PER_PASS`]): those `back` says, forgotten.
    pub(super) fn give_back(&mut self, back: impl Fn(u64) -> bool) -> Vec<u64> {
        let doors: Vec<u64> = self
            .doors
            .iter()
            .copied()
            .filter(|door| back(*door))
            .take(DOORS_PER_PASS)
            .collect();
        for door in &doors {
            self.doors.remove(door);
            self.still.remove(door);
        }
        doors
    }
}

#[derive(Default)]
struct Doors {
    at: Option<Instant>,
    asked: Asked,
    /// The last pass's counts, for the log: locked, kept for the server, doors.
    counts: Option<(usize, usize, usize)>,
    /// The map was not as expected, and the log said so.
    warned: bool,
}

static DOORS: Mutex<Option<Doors>> = Mutex::new(None);

/// Tell the game whether the story's lock is on `door`.
fn lock(game: &Game, door: u64, locked: bool) {
    game.run(
        native!("_SET_DOOR_FLAG_ENABLED"),
        &[json!(door as i64), json!(LOCKED_FLAG), json!(locked)],
    );
}

/// Leaving the server for another, once a frame until [`holds`] says no: the next
/// [`DOORS_PER_PASS`] doors have the story's lock back; the last ones end the step's state.
pub(super) fn give_back(game: &Game) {
    let Ok(mut doors) = DOORS.lock() else {
        return;
    };
    let Some(kept) = doors.as_mut() else {
        return;
    };
    for door in kept.asked.give_back(|_| true) {
        lock(game, door, true);
    }
    if !kept.asked.any() {
        *doors = None;
    }
}

/// Whether a door this game opened is still without the story's lock.
pub(super) fn holds() -> bool {
    DOORS
        .lock()
        .is_ok_and(|doors| doors.as_ref().is_some_and(|doors| doors.asked.any()))
}

/// Once a frame; `features` only in free roam: without them the locks are given back.
pub(super) fn tick(game: &Game, features: Option<&Features>, now: Instant) {
    let Ok(mut doors) = DOORS.lock() else {
        return;
    };
    let doors = doors.get_or_insert_default();
    if !due(doors.at, now) {
        return;
    }
    doors.at = Some(now);
    if features.is_none_or(|features| features.system(SYSTEM)) {
        let back = doors.asked.give_back(|_| true);
        for &door in &back {
            lock(game, door, true);
        }
        if !back.is_empty() {
            doors.counts = None;
            tracing::info!(
                "systems: doors: {} doors have the story's lock back",
                back.len()
            );
        }
        return;
    }
    let kept = crate::world::objects::locked_doors();
    for door in doors.asked.give_back(|door| kept.contains(&door)) {
        lock(game, door, true);
    }
    let Some(pass) = romevi_game::doors::read(game.image(), |door| kept.contains(&door)) else {
        if !doors.warned {
            tracing::warn!("systems: doors: the game's door map is not as expected; left alone");
        }
        doors.warned = true;
        return;
    };
    doors.warned = false;
    let open = doors.asked.open(&pass);
    for &door in &open {
        lock(game, door, false);
    }
    let counts = (pass.open.len(), pass.kept, pass.doors);
    if doors.counts != Some(counts) {
        tracing::info!(
            "systems: doors: {} of the story's doors locked, {} asked to open now; {} kept locked \
             for the server, of {} doors",
            counts.0,
            open.len(),
            counts.1,
            counts.2
        );
    }
    doors.counts = Some(counts);
}

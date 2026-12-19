// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Cars of the game's traffic that move with nobody in them. Far from the player the game's
//! moving traffic is often empty, and gets its drivers as it comes nearer: such a car is never
//! proposed (the server would refuse it as driverless). One that is still empty and moving
//! within [`GHOST_NEAR`] of the player for [`GHOST_FOR`] never got its driver, and shows as a car
//! driving itself: it is told in the log, once while it stays so, and never deleted. The game may
//! still have work that points at the car (someone about to get in), and deleting it under that
//! work crashes the game; its population takes the car away itself.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Faster than this (metres a second) an empty car moves: a parked car nudged in a crash does
/// not. The server's own threshold for a driverless car (`romevi-server`, `DRIVERLESS_SPEED`).
pub(super) const GHOST_SPEED: f32 = 2.0;

/// An empty moving car this near the player that should have its driver by now.
pub(super) const GHOST_NEAR: f32 = 80.0;

/// How long a car is empty and moving near the player, in a row, before it is told.
pub(super) const GHOST_FOR: Duration = Duration::from_secs(6);

/// Looks this far apart (a pause, a census that was not trusted) start every car again: one look
/// after a gap says nothing of the time between.
pub(super) const GHOST_GAP: Duration = Duration::from_secs(2);

/// Whether a speed read (metres a second) is moving; one that is not a number never is.
pub(super) fn moving(speed: f32) -> bool {
    speed.is_finite() && speed > GHOST_SPEED
}

/// Since when each car near the player has been empty and moving, and when it was last seen so.
#[derive(Debug, Default)]
pub(super) struct Watch {
    seen: BTreeMap<u32, Sighting>,
}

#[derive(Clone, Copy, Debug)]
struct Sighting {
    guid: u128,
    first: Instant,
    last: Instant,
    /// It was told as a car that drives itself already.
    told: bool,
}

impl Watch {
    /// Car `handle` (value `guid`) is empty and moving near the player at `now`.
    pub(super) fn empty_and_moving(&mut self, handle: u32, guid: u128, now: Instant) {
        let fresh = Sighting {
            guid,
            first: now,
            last: now,
            told: false,
        };
        let sighting = self.seen.entry(handle).or_insert(fresh);
        if now.saturating_duration_since(sighting.last) > GHOST_GAP || sighting.guid != guid {
            *sighting = fresh;
        }
        sighting.last = now;
    }

    /// Car `handle` was looked at and is not empty and moving near the player: it starts again.
    pub(super) fn calm(&mut self, handle: u32) {
        self.seen.remove(&handle);
    }

    /// The cars empty and moving near the player for [`GHOST_FOR`] in a row at `now` and not
    /// told yet, by handle and value; each is told once while it stays so. Those not seen for
    /// [`GHOST_GAP`] are forgotten. Telling one is no leave to delete it.
    pub(super) fn ghosts(&mut self, now: Instant) -> Vec<(u32, u128)> {
        self.seen
            .retain(|_, sighting| now.saturating_duration_since(sighting.last) <= GHOST_GAP);
        let mut ghosts = Vec::new();
        for (handle, sighting) in &mut self.seen {
            let long_enough = sighting.last.saturating_duration_since(sighting.first) >= GHOST_FOR;
            if long_enough && !sighting.told {
                sighting.told = true;
                ghosts.push((*handle, sighting.guid));
            }
        }
        ghosts
    }
}

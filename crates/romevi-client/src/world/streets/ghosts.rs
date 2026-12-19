// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Cars of the game's traffic that move with nobody in them. Far from the player the game's
//! moving traffic is often empty, and gets its drivers as it comes nearer: such a car is never
//! proposed (the server would refuse it as driverless). One that is still empty and moving
//! within [`GHOST_NEAR`] of the player for [`GHOST_FOR`] never got its driver, and shows as a car
//! driving itself: it is deleted in this game.
//!
//! Deleting a car is not free of risk: the game keeps each car's seat reservations, which people
//! about to get in post to a getting-in job a frame later, and it crashed reading them
//! (`title+0x1b392d5`, 25 to 35 ms after) when such a car was deleted while something still held
//! on to it. So a due car goes only when [`kept`] finds nothing holding on to it at that moment
//! (what is around it is read just before, `super::holding`), and at most [`GHOSTS_PER_LOOK`] a
//! look; one kept starts again from nought.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Faster than this (metres a second) an empty car moves: a parked car nudged in a crash does
/// not. The server's own threshold for a driverless car (`romevi-server`, `DRIVERLESS_SPEED`).
pub(super) const GHOST_SPEED: f32 = 2.0;

/// An empty moving car this near the player that should have its driver by now.
pub(super) const GHOST_NEAR: f32 = 80.0;

/// How long a car is empty and moving near the player, in a row, before it goes.
pub(super) const GHOST_FOR: Duration = Duration::from_secs(6);

/// Looks this far apart (a pause, a census that was not trusted) start every car again: one look
/// after a gap says nothing of the time between.
pub(super) const GHOST_GAP: Duration = Duration::from_secs(2);

/// Cars that drive themselves deleted in one look at most: a burst of deletions in one frame came
/// just before every crash.
pub(super) const GHOSTS_PER_LOOK: usize = 1;

/// Nobody, the player included, may be this near (metres over the ground) a car that is deleted.
pub(super) const KEEP_CLEAR: f32 = 8.0;

/// People this near a due car (metres over the ground) are asked whether they are getting into a
/// vehicle, and cars this near whether they hang on it.
pub(super) const LOOK_AROUND: f32 = 30.0;

/// What the game said of a due car and what is around it, read just before it would go; `None`
/// where a read failed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Around {
    /// Its model is a car (not a trailer, train, bike, boat or aircraft).
    pub(super) car: Option<bool>,
    /// It hangs on something (towed, carried, a trailer's load).
    pub(super) attached: Option<bool>,
    /// Another vehicle hangs on it (a trailer, a towed car).
    pub(super) towing: Option<bool>,
    /// Someone within [`LOOK_AROUND`] is getting into a vehicle, this one or any other.
    pub(super) boarding: Option<bool>,
    /// How near the nearest person is, the player included (metres; infinite with nobody near).
    pub(super) nearest_person: Option<f32>,
}

/// Why a due car stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kept {
    NotACar,
    Attached,
    Towing,
    Boarding,
    PersonNear,
}

impl Kept {
    /// The reason, for the log.
    pub(super) fn reason(self) -> &'static str {
        match self {
            Kept::NotACar => "not a plain car (or its kind unread)",
            Kept::Attached => "it hangs on something (or unread)",
            Kept::Towing => "another vehicle hangs on it (or unread)",
            Kept::Boarding => "someone near is getting into a vehicle (or unread)",
            Kept::PersonNear => "someone is close to it (or unread)",
        }
    }
}

/// Why a due car must stay, or `None` when it may go. A failed read is never proof: every read
/// must say that nothing holds on to the car.
pub(super) fn kept(around: &Around) -> Option<Kept> {
    if around.car != Some(true) {
        Some(Kept::NotACar)
    } else if around.attached != Some(false) {
        Some(Kept::Attached)
    } else if around.towing != Some(false) {
        Some(Kept::Towing)
    } else if around.boarding != Some(false) {
        Some(Kept::Boarding)
    } else if !around
        .nearest_person
        .is_some_and(|nearest| nearest > KEEP_CLEAR)
    {
        Some(Kept::PersonNear)
    } else {
        None
    }
}

/// Whether anyone near a due car is getting into a vehicle, from each one's read (`None`: it
/// failed); one failed read leaves the answer unread. Which vehicle they get into is not asked:
/// `GET_VEHICLE_PED_IS_ENTERING` on other people faulted in this build (`title+0x2146676`), while
/// `IS_PED_GETTING_INTO_A_VEHICLE` is safe. Anyone getting into anything near keeps the car.
pub(super) fn anyone_boarding(reads: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut boarding = false;
    for read in reads {
        boarding |= read?;
    }
    Some(boarding)
}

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
}

impl Watch {
    /// Car `handle` (value `guid`) is empty and moving near the player at `now`.
    pub(super) fn empty_and_moving(&mut self, handle: u32, guid: u128, now: Instant) {
        let sighting = self.seen.entry(handle).or_insert(Sighting {
            guid,
            first: now,
            last: now,
        });
        if now.saturating_duration_since(sighting.last) > GHOST_GAP || sighting.guid != guid {
            *sighting = Sighting {
                guid,
                first: now,
                last: now,
            };
        }
        sighting.last = now;
    }

    /// Car `handle` was looked at and is not empty and moving near the player, or it was deleted
    /// or kept: it starts again.
    pub(super) fn calm(&mut self, handle: u32) {
        self.seen.remove(&handle);
    }

    /// The cars empty and moving near the player for [`GHOST_FOR`] in a row at `now`, by handle
    /// and value, the longest first; those not seen for [`GHOST_GAP`] are forgotten. A car given
    /// stays due until [`Watch::calm`] says it went or was kept.
    pub(super) fn ghosts(&mut self, now: Instant) -> Vec<(u32, u128)> {
        self.seen
            .retain(|_, sighting| now.saturating_duration_since(sighting.last) <= GHOST_GAP);
        let mut ghosts: Vec<(Instant, u32, u128)> = self
            .seen
            .iter()
            .filter(|(_, sighting)| {
                sighting.last.saturating_duration_since(sighting.first) >= GHOST_FOR
            })
            .map(|(handle, sighting)| (sighting.first, *handle, sighting.guid))
            .collect();
        ghosts.sort_by_key(|(first, handle, _)| (*first, *handle));
        ghosts
            .into_iter()
            .map(|(_, handle, guid)| (handle, guid))
            .collect()
    }
}

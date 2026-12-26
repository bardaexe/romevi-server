// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the world counts of its own changes, so that others need not look at it to learn that
//! nothing changed: raised under the world's lock, read without it.
use std::sync::atomic::Ordering;

use crate::world::{World, roster};

impl<L> World<L> {
    /// The roster changed: a seat taken, left, taken back or freed.
    pub(crate) fn roster_changed(&mut self) {
        self.revision += 1;
        self.playing.store(self.count_playing(), Ordering::Release);
        self.whereabouts_changed();
        self.changes.fetch_add(1, Ordering::Release);
    }

    /// Someone is elsewhere, and did not walk there ([`World::whereabouts`]).
    pub(crate) fn whereabouts_changed(&self) {
        self.whereabouts.fetch_add(1, Ordering::Release);
    }

    /// The players connected now, counted seat by seat.
    fn count_playing(&self) -> usize {
        let here = |seat: &&roster::Seat<L>| seat.left.is_none() && seat.connection != 0;
        self.seats.values().filter(here).count()
    }

    /// In the tests: the count kept is the count there is, so no change went by unsaid.
    #[cfg(test)]
    pub(crate) fn check_playing(&self) {
        let kept = self.playing.load(Ordering::Acquire);
        assert_eq!(kept, self.count_playing(), "a seat changed, not the roster");
    }

    /// A player's pose, or the health or death their seat keeps, changed.
    pub(crate) fn pose_changed(&mut self) {
        self.pose_revision += 1;
        self.changes.fetch_add(1, Ordering::Release);
    }

    /// A seat changed in what the script host reads of it but the roster does not count: its
    /// game's report of free roam.
    pub(crate) fn seat_changed(&mut self) {
        self.seats_revision += 1;
        self.whereabouts_changed();
        self.changes.fetch_add(1, Ordering::Release);
    }
}

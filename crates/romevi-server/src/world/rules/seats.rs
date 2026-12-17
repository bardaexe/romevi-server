// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The roster: seats taken, placed in the world, taken back and freed.
use crate::world::World;
use crate::world::roster::{GRACE, Handover};
use romevi_session::{FREE_ROAM_WITHIN, Motion, PlayerId};
use std::time::Instant;

impl<L> World<L> {
    /// A fresh connection number. Numbers wrap but skip 0, which means "no connection".
    pub(crate) fn connect(&mut self) -> u64 {
        let number = self.next_connection;
        self.next_connection = self.next_connection.wrapping_add(1).max(1);
        number
    }

    /// The player's last accepted transform.
    pub(crate) fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform> {
        self.players.get(&id)?.motion?.transform
    }

    /// A resource took `id` out of the world until their game confirms a spawn again: their
    /// motion is gone and the movement check starts over. The seat keeps their model.
    pub(crate) fn despawned(&mut self, id: PlayerId) {
        if let Some(seat) = self.seats.get_mut(&id) {
            seat.spawned = false;
            seat.motion.restart();
        }
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = None;
        }
        self.pose_revision += 1;
    }

    /// A confirmed spawn puts `id` at `spawn` if they are out of the world: their first pose,
    /// in the model of their last accepted sample, so the other games make them in it at once.
    /// One already in the world stays where they are. False when the movement check refuses the
    /// place or the seat is gone.
    pub(crate) fn placed(
        &mut self,
        id: PlayerId,
        spawn: romevi_session::Transform,
        now: Instant,
    ) -> bool {
        let Some(seat) = self.seats.get_mut(&id) else {
            return false;
        };
        if seat.spawned {
            return true;
        }
        if !seat.motion.authorize_teleport(spawn, now) {
            return false;
        }
        seat.spawned = true;
        seat.standing.respawn();
        self.pose_revision += 1;
        let first = spawn.with_model(seat.model);
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = Some(Motion {
                sequence: 0,
                transform: Some(first),
            });
        }
        true
    }

    /// Free `id`'s seat: the seat, its routing bucket and its place on the roster.
    pub(crate) fn remove(&mut self, id: PlayerId) {
        self.seats.remove(&id);
        self.entities.routing.forget(id);
        if self.players.remove(&id).is_some() {
            self.revision += 1;
        }
    }

    /// Free every seat whose connection ended at least [`GRACE`] before `now`.
    pub(crate) fn expire(&mut self, now: Instant) {
        let over: Vec<PlayerId> = self
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.left
                    .is_some_and(|left| now.saturating_duration_since(left) >= GRACE)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in over {
            info!(
                "player",
                "{} (player {}) did not come back: the seat is free",
                self.name(id),
                id.get()
            );
            self.remove(id);
        }
    }

    /// Whether the seats are to be walked for expiry at `now`: a seat may be due to be freed.
    pub(crate) fn expiry_due(&self, now: Instant) -> bool {
        self.next_expiry.is_none_or(|next| now >= next)
    }

    /// After every seat was walked for expiry at `now`: the earliest time one can be due next.
    /// A seat left is freed [`GRACE`] after it was left; a game not yet in free roam is let go
    /// [`FREE_ROAM_WITHIN`] after the seat began to wait. Both count from a time set under the
    /// world's lock, so one set after this walk counts from `now` or later: no walk is needed
    /// before the earliest of the seats' times and `now` plus the shorter of the two.
    pub(crate) fn plan_expiry(&mut self, now: Instant) {
        let latest = now + GRACE.min(FREE_ROAM_WITHIN);
        let due = self.seats.values().flat_map(|seat| {
            let grace = seat.left.map(|left| left + GRACE);
            let free_roam = seat
                .loaded
                .is_none()
                .then(|| seat.waiting + FREE_ROAM_WITHIN);
            [grace, free_roam]
        });
        self.next_expiry = Some(due.flatten().fold(latest, Instant::min));
        #[cfg(test)]
        {
            self.expiry_walks += 1;
        }
    }

    /// The roster side of a `RESUME`: the player's old motion no longer counts, and who holds
    /// the seat changed.
    pub(crate) fn retake(&mut self, handover: &Handover) {
        if let Some(player) = self.players.get_mut(&handover.id) {
            player.motion = None;
        }
        self.revision += 1;
        info!(
            "player",
            "player {} ({}) is back, on connection {}",
            handover.id.get(),
            self.name(handover.id),
            handover.to
        );
    }

    /// The player's name, for the log.
    pub(crate) fn name(&self, id: PlayerId) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {}", id.get()), |p| p.name.clone())
    }
}

#[cfg(test)]
impl<L> World<L> {
    /// Move every departure `by` into the past, so tests need not wait out the grace time. The
    /// next expiry is walked for at once.
    pub(crate) fn rewind_departures(&mut self, by: std::time::Duration) {
        for seat in self.seats.values_mut() {
            if let Some(earlier) = seat.left.and_then(|left| left.checked_sub(by)) {
                seat.left = Some(earlier);
            }
        }
        self.next_expiry = None;
    }

    /// Move every seat's wait for free roam `by` into the past, so tests need not wait it out.
    /// The next expiry is walked for at once.
    pub(crate) fn rewind_waits(&mut self, by: std::time::Duration) {
        for seat in self.seats.values_mut() {
            seat.waiting -= by;
        }
        self.next_expiry = None;
    }
}

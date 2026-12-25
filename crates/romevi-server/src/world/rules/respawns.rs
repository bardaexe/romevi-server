// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who comes back to life by themselves now (`crate::world::respawns`, the default death
//! system).
use std::time::Instant;

use romevi_session::PlayerId;

use crate::world::World;
use crate::world::respawns::{self, Fallen, Place, Rule};

impl<L> World<L> {
    /// Whether anyone is dead, or was at the last [`Self::respawns_due`]: cheap, so the owner's
    /// rule is read only then.
    pub(crate) fn anyone_fallen(&self) -> bool {
        self.seats
            .values()
            .any(|seat| seat.standing.dead() || seat.fallen != Fallen::Up)
    }

    /// The players whose wait is over at `now` under the owner's `rule` (a bucket's and a
    /// player's own rule count first), each with where they come back; each once. A player whose
    /// game is not in the world, whose connection dropped or who spectates waits on, and comes
    /// back when they are there again.
    pub(crate) fn respawns_due(&mut self, rule: &Rule, now: Instant) -> Vec<(PlayerId, Place)> {
        let ids: Vec<PlayerId> = self.seats.keys().copied().collect();
        let mut due = Vec::new();
        for id in ids {
            let on = self
                .system_overrides(id)
                .get(respawns::SYSTEM)
                .copied()
                .unwrap_or(rule.on);
            let spectating = self.spectating(id);
            let epoch = self.world_epoch;
            let pose = self.pose(id);
            let Some(seat) = self.seats.get_mut(&id) else {
                continue;
            };
            let dead = seat.standing.dead();
            let here = seat.left.is_none() && seat.loaded == Some(epoch) && !spectating;
            if dead && !here && seat.fallen != Fallen::Up {
                continue;
            }
            let when = seat.fallen.since(now);
            if !seat.fallen.due((dead, on), rule.after, now) {
                continue;
            }
            let died = pose.map_or(seat.died_at, |pose| {
                Some(Place {
                    position: pose.position(),
                    heading: pose.heading(),
                })
            });
            if let Some(died) = died {
                due.push((
                    id,
                    respawns::place(&rule.points, &mut seat.trail, died, when),
                ));
            }
        }
        due
    }
}

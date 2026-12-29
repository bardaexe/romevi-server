// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared vehicles (`crate::world::vehicles` names the events and the pending decisions): who is
//! in the world, the entities' upkeep, what games ask (`proposals`) and what resources do with
//! entities (`resources`).
mod alarm;
#[cfg(test)]
mod alarm_tests;
mod at_station;
mod condition;
#[cfg(test)]
mod condition_tests;
mod emergency;
pub(crate) mod fill_up;
#[cfg(test)]
mod fill_up_tests;
pub(crate) mod fuel;
#[cfg(test)]
mod fuel_tests;
pub(crate) mod held;
pub(crate) mod owners;
mod parts;
#[cfg(test)]
mod parts_tests;
mod proposals;
mod radio;
pub(crate) mod repair_service;
#[cfg(test)]
mod repair_service_tests;
mod resources;
mod state;
#[cfg(test)]
mod state_tests;

use std::time::Instant;

use romevi_session::PlayerId;

use crate::world::World;
use crate::world::entities::{self, Happening, Presence, Refusal};

impl<L> World<L> {
    /// Whether `id`'s game is in the server's world now: connected, with the current world
    /// loaded and, where the server requires one, spawned.
    pub(crate) fn in_world(&self, id: PlayerId, requires_spawn: bool) -> bool {
        self.seats.get(&id).is_some_and(|seat| {
            seat.left.is_none()
                && seat.connection != 0
                && seat.loaded == Some(self.world_epoch)
                && (seat.spawned || !requires_spawn)
        })
    }

    /// Everyone on the server, as the registry needs them. A spectator is placed nowhere: their
    /// body is parked away from what they watch, so no rule picks their game for a place.
    pub(crate) fn presences(&self, now: Instant, requires_spawn: bool) -> Vec<Presence> {
        self.players
            .keys()
            .map(|id| {
                let heard = self.seats.get(id).and_then(|seat| seat.heard);
                Presence {
                    id: *id,
                    position: self
                        .pose(*id)
                        .filter(|_| !self.spectating(*id))
                        .map(|pose| pose.position()),
                    active: self.in_world(*id, requires_spawn)
                        && heard.is_some_and(|heard| {
                            now.saturating_duration_since(heard) < entities::SILENT
                        }),
                }
            })
            .collect()
    }

    /// Hand over, give up seats, let abandoned entities go: at most every
    /// [`entities::MAINTAIN_EVERY`]. `lifetimes` (the owner's settings) is read only then.
    pub(crate) fn maintain_entities(
        &mut self,
        now: Instant,
        requires_spawn: bool,
        lifetimes: impl FnOnce() -> entities::Lifetimes,
    ) -> Vec<Happening> {
        if !self.entities.due(now) {
            return Vec::new();
        }
        // After the server stood still every player counts as heard now, or the first sync read
        // would put all the others out of their seats.
        if self.entities.held_up(now) {
            for seat in self.seats.values_mut().filter(|seat| seat.heard.is_some()) {
                seat.heard = Some(now);
            }
        }
        let presences = self.presences(now, requires_spawn);
        let withheld = self
            .sight
            .marks()
            .withheld(presences.iter().map(|presence| presence.id));
        self.entities.withhold(withheld);
        let mut happenings = self.entities.maintain(now, &presences, lifetimes());
        happenings.extend(self.keep_riders());
        happenings
    }

    /// Where `player` is, if they hold their seat on `connection` and are in the world. A
    /// spectator's game asks for nothing (proposals, seats, pickups, the streets'): absent.
    pub(crate) fn member_at(
        &self,
        player: PlayerId,
        connection: u64,
        requires_spawn: bool,
    ) -> Result<Option<[f32; 3]>, Refusal> {
        let held = self
            .seats
            .get(&player)
            .is_some_and(|seat| seat.connection == connection && seat.left.is_none());
        if !held || !self.in_world(player, requires_spawn) || self.spectating(player) {
            return Err(Refusal::Absent);
        }
        Ok(self.pose(player).map(|pose| pose.position()))
    }
}

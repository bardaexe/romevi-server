// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared vehicles, the hub's side (`world::vehicles` names the events and the pending
//! decisions): who is in the world, the entities' upkeep, what games ask (`proposals`) and what
//! resources do with entities (`resources`).
mod proposals;
mod resources;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use crate::app::{Hub, Lobby};
use crate::world::entities::{self, Happening, Presence, Refusal};

impl Hub {
    /// Whether `id`'s game is in the server's world now: connected, with the current world
    /// loaded and, where the server requires one, spawned.
    pub(crate) fn in_world(&self, lobby: &Lobby, id: PlayerId) -> bool {
        lobby.seats.get(&id).is_some_and(|seat| {
            seat.left.is_none()
                && seat.connection != 0
                && seat.loaded == Some(lobby.world_epoch)
                && (seat.spawned || !self.requires_spawn())
        })
    }

    /// A time the owner sets in seconds with convar `name` (0: for ever), `default` when not
    /// set.
    pub(crate) fn seconds(&self, name: &str, default: Duration) -> Option<Duration> {
        let set = self
            .convars
            .read()
            .ok()
            .and_then(|convars| convars.get(name)?.trim().parse::<u64>().ok());
        match set {
            Some(0) => None,
            Some(seconds) => Some(Duration::from_secs(seconds)),
            None => Some(default),
        }
    }

    /// How long an abandoned vehicle stays (`vehicle_abandon_seconds`, 600 when not set) and a
    /// dead ped (`ped_dead_remove_seconds`, 60); 0 for ever.
    pub(crate) fn lifetimes(&self) -> entities::Lifetimes {
        entities::Lifetimes {
            abandon: self.seconds("vehicle_abandon_seconds", entities::DEFAULT_ABANDON),
            dead: self.seconds("ped_dead_remove_seconds", entities::DEFAULT_DEAD),
            streets: self.street_limits(),
        }
    }

    /// Everyone on the server, as the registry needs them.
    pub(crate) fn presences(&self, lobby: &Lobby, now: Instant) -> Vec<Presence> {
        lobby
            .players
            .keys()
            .map(|id| {
                let heard = lobby.seats.get(id).and_then(|seat| seat.heard);
                Presence {
                    id: *id,
                    position: lobby.pose(*id).map(|pose| pose.position()),
                    active: self.in_world(lobby, *id)
                        && heard.is_some_and(|heard| {
                            now.saturating_duration_since(heard) < entities::SILENT
                        }),
                }
            })
            .collect()
    }

    /// Hand over, give up seats, let abandoned entities go: at most every
    /// [`entities::MAINTAIN_EVERY`].
    pub(crate) fn maintain_entities(&self, lobby: &mut Lobby, now: Instant) -> Vec<Happening> {
        if !lobby.entities.due(now) {
            return Vec::new();
        }
        let presences = self.presences(lobby, now);
        let lifetimes = self.lifetimes();
        lobby.entities.maintain(now, &presences, lifetimes)
    }

    /// Where `member` is, if they hold their seat and are in the world.
    pub(crate) fn member_at(
        &self,
        lobby: &Lobby,
        player: PlayerId,
        connection: u64,
    ) -> Result<Option<[f32; 3]>, Refusal> {
        let held = lobby
            .seats
            .get(&player)
            .is_some_and(|seat| seat.connection == connection && seat.left.is_none());
        if !held || !self.in_world(lobby, player) {
            return Err(Refusal::Absent);
        }
        Ok(lobby.pose(player).map(|pose| pose.position()))
    }
}

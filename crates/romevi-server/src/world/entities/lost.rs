// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An entity its simulating game lost (the game removed its copy, or could not make it): it goes
//! to another game that shows it, never straight back to one that lost it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use super::*;

/// A game that lost an entity is not handed it again for this long: two games that each lose it
/// would otherwise pass it back and forth.
pub(crate) const LOST_BLOCK: Duration = Duration::from_secs(30);
/// Entities a game loses in a minute, at most: a few when its pools fill.
pub(crate) const MAX_LOST_PER_MINUTE: u32 = 60;
const MINUTE: Duration = Duration::from_secs(60);

/// How many entities each player's game lost in the current minute, and since when it runs.
pub(super) type Losses = BTreeMap<PlayerId, (Instant, u32)>;

impl Registry {
    /// `player`'s game lost `id`, which it simulates. Nobody simulates it, nor what is simulated
    /// with it (a car's peds, a seated ped's car and the others in it), until the next round of
    /// [`Registry::maintain`] gives it to the game near it that would have it, of those that did
    /// not lose it within [`LOST_BLOCK`]; one of the streets' own that no such game can take
    /// leaves the world then. A report from a game that does not simulate it, or about a car a
    /// player drives (the driver's game keeps it), changes nothing. The hand-overs it made.
    pub(crate) fn lost(
        &mut self,
        player: PlayerId,
        id: EntityId,
        now: Instant,
    ) -> Result<Vec<Happening>, Refusal> {
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        if entity.simulator != Some(player) || entity.player_driver().is_some() {
            return Ok(Vec::new());
        }
        let mut happenings = Vec::new();
        for member in self.unit_of(id) {
            if let Some(entity) = self.entities.get_mut(&member) {
                entity.lost.retain(|(by, _)| *by != player);
                entity.lost.push((player, now));
            }
            happenings.extend(self.hand(member, None));
        }
        Ok(happenings)
    }

    /// Whether `player`'s game may lose `id` at `now`, as [`MAX_LOST_PER_MINUTE`] has it. An
    /// entity it does not simulate counts for nothing.
    pub(crate) fn may_lose(&mut self, player: PlayerId, id: EntityId, now: Instant) -> bool {
        if self
            .get(id)
            .is_none_or(|entity| entity.simulator != Some(player))
        {
            return true;
        }
        self.losses
            .retain(|_, (since, _)| now.saturating_duration_since(*since) < MINUTE);
        let (_, count) = self.losses.entry(player).or_insert((now, 0));
        *count = count.saturating_add(1);
        *count <= MAX_LOST_PER_MINUTE
    }

    /// `id` and what is simulated with it: the vehicle it sits in or is, and the peds seated in
    /// that vehicle.
    pub(super) fn unit_of(&self, id: EntityId) -> Vec<EntityId> {
        let vehicle = self.seat_of(holder(id)).map_or(id, |(vehicle, _)| vehicle);
        let mut unit = vec![vehicle];
        if let Some(entity) = self.entities.get(&vehicle) {
            unit.extend(
                entity
                    .seats
                    .values()
                    .filter(|holder| is_ped(**holder))
                    .filter_map(|holder| EntityId::new(holder.get())),
            );
        }
        unit
    }

    /// The losses older than [`LOST_BLOCK`] are forgotten: those games may have it again.
    pub(super) fn forget_losses(&mut self, now: Instant) {
        for entity in self.entities.values_mut() {
            entity
                .lost
                .retain(|(_, at)| now.saturating_duration_since(*at) < LOST_BLOCK);
        }
    }
}

impl Entity {
    /// One of the streets' own that a game lost and no game took over this round: the game's
    /// population let it go, and no other game shows it.
    pub(super) fn lost_by_all(&self) -> bool {
        self.ambient() && self.simulator.is_none() && !self.lost.is_empty()
    }
}

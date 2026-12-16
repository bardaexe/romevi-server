// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Objects that resources create (`crate::world::objects` names the pickups' events): props,
//! doors and pickups made, locked and taken.
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{Detail, EntityId, Role, object_flag};
use romevi_session::resource::Event;
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Refusal};
use crate::world::objects::{COLLECTED, PICKUP_REACH, answer};

impl<L> World<L> {
    /// Whether `player`, at `at`, may take pickup `entity` now.
    pub(crate) fn may_take(
        &self,
        player: PlayerId,
        entity: EntityId,
        at: Option<[f32; 3]>,
    ) -> Result<(), Refusal> {
        let pickup = self
            .entities
            .get(entity)
            .filter(|e| e.object().is_some_and(|o| o.role == Role::Pickup))
            // A pickup of another routing bucket is not in this player's world.
            .filter(|e| e.bucket == self.entities.routing.bucket_of(player))
            .ok_or(Refusal::Unknown)?;
        if pickup
            .object()
            .is_some_and(|o| o.flags & object_flag::HIDDEN != 0)
        {
            return Err(Refusal::Taken);
        }
        if self
            .seats
            .get(&player)
            .is_none_or(|seat| seat.standing.dead())
        {
            return Err(Refusal::Absent);
        }
        let at = at.ok_or(Refusal::Absent)?;
        if entities::distance(at, pickup.position()) > PICKUP_REACH {
            return Err(Refusal::TooFar);
        }
        Ok(())
    }

    /// `player` has pickup `entity`: hidden for everyone until it comes back.
    pub(crate) fn taken(
        &mut self,
        player: PlayerId,
        entity: EntityId,
        now: Instant,
        decisions: &mut Decisions,
    ) {
        let Some(pickup) = self.entities.get_mut(entity) else {
            return;
        };
        let model = pickup.model;
        pickup.pickup.taken = Some(now);
        if let Detail::Object(object) = &mut pickup.detail {
            object.flags |= object_flag::HIDDEN;
        }
        info!(
            "pickup",
            "{} took pickup {entity} · #{}",
            self.name(player),
            player.get()
        );
        if let Some(answer) = answer(entity, None) {
            decisions.order([player], &answer);
        }
        if let Ok(event) = Event::new(
            COLLECTED,
            vec![json!({"pickup": entity.get(), "model": model as i64})],
        ) {
            decisions.resources.push((player.get(), event));
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources do with entities: delete them, seat players, and hurt, wreck or repair
//! vehicles by the server's word.
use std::time::Instant;

use romevi_session::entity::{EntityId, FULL_HEALTH, Kind, status};
use romevi_session::{PlayerId, VehicleLook};
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Happening, Refusal, Removal};
use crate::world::rules::told;
use crate::world::vehicles::{DESTROYED, entered, event, seat_order};

/// The engine health a wreck has: the game's own floor.
const WRECKED_ENGINE: f32 = -4000.0;

impl<L> World<L> {
    /// `DeleteEntity`: what was decided, none when it was not there.
    pub(crate) fn delete_entity(&mut self, id: EntityId) -> Option<Decisions> {
        let happenings = self.entities.take_out(id, Removal::Deleted);
        if happenings.is_empty() {
            return None;
        }
        let mut decisions = Decisions::default();
        told(happenings, &mut decisions);
        Some(decisions)
    }

    /// Every entity of `kind`, by id.
    #[cfg(test)]
    pub(crate) fn entities_of(&self, kind: Kind) -> Vec<EntityId> {
        self.entities
            .all()
            .filter(|entity| entity.kind == kind)
            .map(|entity| entity.id)
            .collect()
    }

    /// `player:PutInVehicle`: put `player` in `seat` of `id`, whoever had it; their game is
    /// ordered to.
    pub(crate) fn put_in_vehicle(
        &mut self,
        player: PlayerId,
        (id, seat): (EntityId, i8),
        now: Instant,
        requires_spawn: bool,
    ) -> Result<Decisions, Refusal> {
        let mut decisions = Decisions::default();
        if !self.in_world(player, requires_spawn) {
            return Err(Refusal::Absent);
        }
        let sat = self.entities.sit(player, id, seat, None, true, now)?;
        decisions.order([player], &seat_order(id, Some(seat)));
        for happening in &sat.happenings {
            if let Happening::Left {
                player: displaced,
                entity,
                ..
            } = happening
            {
                decisions.order([*displaced], &seat_order(*entity, None));
            }
        }
        if let Some((before, from_seat)) = sat.from.filter(|(before, _)| *before != id) {
            told(
                vec![Happening::Left {
                    player,
                    entity: before,
                    seat: from_seat,
                }],
                &mut decisions,
            );
        }
        if sat.from != Some((id, seat)) {
            decisions
                .resources
                .extend(entered(player, id, seat, sat.from));
        }
        told(sat.happenings, &mut decisions);
        Ok(decisions)
    }

    /// `player:LeaveVehicle`: take `player` out of `id`; their game is ordered to. None when
    /// they were not in it.
    pub(crate) fn take_out_of_vehicle(
        &mut self,
        player: PlayerId,
        id: EntityId,
    ) -> Option<Decisions> {
        if self
            .entities
            .seat_of(player)
            .is_none_or(|(entity, _)| entity != id)
        {
            return None;
        }
        let (entity, seat) = self.entities.leave(player)?;
        let mut decisions = Decisions::default();
        decisions.order([player], &seat_order(entity, None));
        told(
            vec![Happening::Left {
                player,
                entity,
                seat,
            }],
            &mut decisions,
        );
        Some(decisions)
    }

    // Vehicles hurt and wrecked by the server. An explosion's damage to a shared vehicle is
    // its simulating game's (its reports, and the explosion it claims: `rules/blasts/`);
    // these are for the server's own word.

    /// The vehicles within `radius` of `at`, with their distance.
    #[allow(
        dead_code,
        reason = "no caller yet: explosions leave vehicles to their games"
    )]
    pub(crate) fn vehicles_near(&self, at: [f32; 3], radius: f32) -> Vec<(EntityId, f32)> {
        self.entities
            .near(at, radius)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| (entity.id, entities::distance(at, entity.position())))
            .filter(|(_, distance)| *distance <= radius)
            .collect()
    }

    /// Lower a vehicle's engine and body health by these amounts (the game's units). At an
    /// engine health of [`WRECKED_ENGINE`] it is wrecked ([`World::wreck_vehicle`]). Like every
    /// change a resource makes, its simulating game takes the new state up. Whether it is
    /// wrecked now, and what was decided.
    #[allow(
        dead_code,
        reason = "no caller yet: explosions leave vehicles to their games"
    )]
    pub(crate) fn damage_vehicle(
        &mut self,
        id: EntityId,
        engine: f32,
        body: f32,
    ) -> Result<(bool, Decisions), Refusal> {
        if !engine.is_finite() || !body.is_finite() || engine < 0.0 || body < 0.0 {
            return Err(Refusal::State);
        }
        let mut wrecked = false;
        self.entities.change(id, |state| {
            state.engine = (state.engine - engine).max(WRECKED_ENGINE);
            state.body = (state.body - body).max(0.0);
            wrecked = state.engine <= WRECKED_ENGINE && state.flags & status::DESTROYED == 0;
        })?;
        let decisions = if wrecked {
            self.wreck_vehicle(id)?
        } else {
            Decisions::default()
        };
        Ok((wrecked, decisions))
    }

    /// Wreck a vehicle: destroyed, no health left. Resources hear `romevi:vehicleDestroyed`.
    pub(crate) fn wreck_vehicle(&mut self, id: EntityId) -> Result<Decisions, Refusal> {
        let mut was = false;
        self.entities.change(id, |state| {
            was = state.flags & status::DESTROYED != 0;
            state.flags |= status::DESTROYED;
            state.flags &= !status::ENGINE;
            state.engine = WRECKED_ENGINE;
            state.body = 0.0;
        })?;
        let mut decisions = Decisions::default();
        if !was {
            decisions
                .resources
                .extend(event(DESTROYED, json!({"vehicle": id.get()})).map(|event| (0, event)));
        }
        Ok(decisions)
    }

    /// `vehicle:Repair`: vehicle `id`'s engine and body whole again and no part broken; its
    /// simulating game takes the repair up and every game shows it. A wreck stays a wreck.
    pub(crate) fn repair_vehicle(&mut self, id: EntityId) -> Result<(), Refusal> {
        self.vehicle(id)?;
        if self.entities.destroyed(id) {
            return Err(Refusal::Wrecked);
        }
        self.entities.change(id, |state| {
            state.engine = FULL_HEALTH;
            state.body = FULL_HEALTH;
            state.damage = 0;
        })
    }

    /// `vehicle:SetParts`: vehicle `id` looks like `look` (checked); every game is told.
    pub(crate) fn set_vehicle_look(
        &mut self,
        id: EntityId,
        look: VehicleLook,
    ) -> Result<Decisions, Refusal> {
        self.vehicle(id)?;
        look.check().map_err(|_| Refusal::State)?;
        let mut decisions = Decisions::default();
        decisions.everyone.extend(self.vehicle_looks.set(id, look));
        Ok(decisions)
    }

    /// `vehicle:ClearParts`: vehicle `id` has no look of a resource's; every game is told.
    pub(crate) fn clear_vehicle_look(&mut self, id: EntityId) -> Result<Decisions, Refusal> {
        self.vehicle(id)?;
        let mut decisions = Decisions::default();
        decisions.everyone.extend(self.vehicle_looks.clear(id));
        Ok(decisions)
    }

    /// Shared vehicle `id`, or why not.
    fn vehicle(&self, id: EntityId) -> Result<(), Refusal> {
        match self.entities.get(id) {
            Some(entity) if entity.kind == Kind::Vehicle => Ok(()),
            _ => Err(Refusal::Unknown),
        }
    }
}

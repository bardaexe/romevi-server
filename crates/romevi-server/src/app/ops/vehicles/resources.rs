// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources do with entities: create, delete, read and change them, seat players, and
//! hurt or wreck vehicles by the server's word.
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{Body, EntityId, Kind, status};
use serde_json::{Value, json};

use crate::app::Hub;
use crate::app::ops::happenings::told;
use crate::world::decisions::Decisions;
use crate::world::entities::{self, Entity, Happening, Orphan, Refusal, Removal};
use crate::world::vehicles::{DESTROYED, SEAT_ORDER, entered, event};

impl Hub {
    // What resources do with entities.

    /// `CreateVehicle`: a vehicle at rest at `body`, brought in by `resource` (within its
    /// limits, `crate::app::ops::peds`).
    pub(crate) fn create_vehicle(
        &self,
        resource: &str,
        model: u64,
        body: &Body,
    ) -> Result<EntityId, Refusal> {
        self.create_for(
            resource,
            Kind::Vehicle,
            model,
            body,
            romevi_session::entity::Detail::None,
        )
    }

    /// `DeleteEntity`: whether it was there.
    pub(crate) fn delete_entity(&self, id: EntityId) -> bool {
        let happenings = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.entities.take_out(id, Removal::Deleted)
        };
        if happenings.is_empty() {
            return false;
        }
        let mut decisions = Decisions::default();
        told(happenings, &mut decisions);
        self.send(decisions);
        true
    }

    /// Read an entity.
    pub(crate) fn with_entity<T>(
        &self,
        id: EntityId,
        read: impl FnOnce(&Entity) -> T,
    ) -> Option<T> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.get(id).map(read)
    }

    /// Every vehicle, by id.
    #[cfg(test)]
    pub(crate) fn vehicles(&self) -> Vec<EntityId> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .entities
            .all()
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.id)
            .collect()
    }

    /// Change an entity's state: the server's word over its simulator's.
    pub(crate) fn change_entity(
        &self,
        id: EntityId,
        edit: impl FnOnce(&mut Body),
    ) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.change(id, edit)
    }

    pub(crate) fn lock_vehicle(&self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.set_locked(id, locked)
    }

    pub(crate) fn set_orphan(&self, id: EntityId, orphan: Orphan) -> Result<(), Refusal> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.set_orphan(id, orphan)
    }

    /// The vehicle and seat `player` has.
    pub(crate) fn vehicle_of(&self, player: PlayerId) -> Option<(EntityId, i8)> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.seat_of(player)
    }

    /// `player:PutInVehicle`: put `player` in `seat` of `id`, whoever had it; their game is
    /// ordered to.
    pub(crate) fn put_in_vehicle(
        &self,
        player: PlayerId,
        id: EntityId,
        seat: i8,
    ) -> Result<(), Refusal> {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if !self.in_world(&lobby, player) {
                return Err(Refusal::Absent);
            }
            let sat = lobby
                .entities
                .sit(player, id, seat, None, true, Instant::now())?;
            if let Some(order) = event(SEAT_ORDER, json!({"entity": id.get(), "seat": seat})) {
                decisions.order([player], &order);
            }
            for happening in &sat.happenings {
                if let Happening::Left {
                    player: displaced,
                    entity,
                    ..
                } = happening
                    && let Some(order) = event(
                        SEAT_ORDER,
                        json!({"entity": entity.get(), "seat": Value::Null}),
                    )
                {
                    decisions.order([*displaced], &order);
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
        }
        self.send(decisions);
        Ok(())
    }

    /// `player:LeaveVehicle`: take `player` out of `id`; their game is ordered to. Whether they
    /// were in it.
    pub(crate) fn take_out_of_vehicle(&self, player: PlayerId, id: EntityId) -> bool {
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if lobby
                .entities
                .seat_of(player)
                .is_none_or(|(entity, _)| entity != id)
            {
                return false;
            }
            let Some((entity, seat)) = lobby.entities.leave(player) else {
                return false;
            };
            if let Some(order) = event(
                SEAT_ORDER,
                json!({"entity": entity.get(), "seat": Value::Null}),
            ) {
                decisions.order([player], &order);
            }
            told(
                vec![Happening::Left {
                    player,
                    entity,
                    seat,
                }],
                &mut decisions,
            );
        }
        self.send(decisions);
        true
    }

    // Vehicles hurt and wrecked by the server. An explosion's damage to a shared vehicle is
    // its simulating game's (its reports, and the explosion it claims: `app/ops/blasts/`);
    // these are for the server's own word.

    /// The vehicles within `radius` of `at`, with their distance.
    #[allow(
        dead_code,
        reason = "no caller yet: explosions leave vehicles to their games"
    )]
    pub(crate) fn vehicles_near(&self, at: [f32; 3], radius: f32) -> Vec<(EntityId, f32)> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .entities
            .near(at, radius)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| (entity.id, entities::distance(at, entity.position())))
            .filter(|(_, distance)| *distance <= radius)
            .collect()
    }

    /// Lower a vehicle's engine and body health by these amounts (the game's units). At an
    /// engine health of -4000 it is wrecked ([`Hub::wreck_vehicle`]). Like every change a
    /// resource makes, its simulating game takes the new state up. Whether it is wrecked now.
    #[allow(
        dead_code,
        reason = "no caller yet: explosions leave vehicles to their games"
    )]
    pub(crate) fn damage_vehicle(
        &self,
        id: EntityId,
        engine: f32,
        body: f32,
    ) -> Result<bool, Refusal> {
        if !engine.is_finite() || !body.is_finite() || engine < 0.0 || body < 0.0 {
            return Err(Refusal::State);
        }
        let mut wrecked = false;
        self.change_entity(id, |state| {
            state.engine = (state.engine - engine).max(-4000.0);
            state.body = (state.body - body).max(0.0);
            wrecked = state.engine <= -4000.0 && state.flags & status::DESTROYED == 0;
        })?;
        if wrecked {
            self.wreck_vehicle(id)?;
        }
        Ok(wrecked)
    }

    /// Wreck a vehicle: destroyed, no health left. Resources hear `romevi:vehicleDestroyed`.
    pub(crate) fn wreck_vehicle(&self, id: EntityId) -> Result<(), Refusal> {
        let mut was = false;
        self.change_entity(id, |state| {
            was = state.flags & status::DESTROYED != 0;
            state.flags |= status::DESTROYED;
            state.flags &= !status::ENGINE;
            state.engine = -4000.0;
            state.body = 0.0;
        })?;
        if !was {
            let mut decisions = Decisions::default();
            decisions
                .resources
                .extend(event(DESTROYED, json!({"vehicle": id.get()})).map(|event| (0, event)));
            self.send(decisions);
        }
        Ok(())
    }
}

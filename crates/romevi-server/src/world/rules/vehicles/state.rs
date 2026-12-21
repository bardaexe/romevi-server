// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's state the server keeps in its detail (protocol 28): its engine lock. The views
//! carry it to every game that shows the car, and each game puts it on its copy; nothing is
//! ordered.
//!
//! While a vehicle's engine is locked the server keeps its engine off in what it holds: locking
//! turns it off (as `vehicle:SetEngineOn(false)` does), a resource's `SetEngineOn(true)` is
//! refused, and a simulator's report that has it running is stored without it
//! (`Registry::report`).
use romevi_session::entity::{Detail, EntityId, Kind, VehicleDetail, status};

use crate::world::World;
use crate::world::entities::Refusal;

impl<L> World<L> {
    /// What the server decided of vehicle `id` (its radio, engine lock, dirt and plate); none
    /// for an entity that is not a vehicle, or not there.
    pub(crate) fn vehicle_state(&self, id: EntityId) -> Option<VehicleDetail> {
        self.entities
            .get(id)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.detail.vehicle_detail())
    }

    /// Change what the server decided of vehicle `id`.
    fn edit_vehicle_state(
        &mut self,
        id: EntityId,
        edit: impl FnOnce(&mut VehicleDetail),
    ) -> Result<(), Refusal> {
        let mut vehicle = self.vehicle_state(id).ok_or(Refusal::Unknown)?;
        edit(&mut vehicle);
        self.entities
            .set_detail(id, |detail| *detail = Detail::vehicle(vehicle))
    }

    /// `vehicle:SetEngineLocked`: lock or unlock vehicle `id`'s engine. Locking turns a running
    /// engine off, and its simulating game takes the state up.
    pub(crate) fn lock_engine(&mut self, id: EntityId, locked: bool) -> Result<(), Refusal> {
        self.edit_vehicle_state(id, |vehicle| vehicle.engine_locked = locked)?;
        let running = self
            .entities
            .get(id)
            .is_some_and(|entity| entity.body.flags & status::ENGINE != 0);
        if locked && running {
            self.set_engine_on(id, false)?;
        }
        Ok(())
    }

    /// `vehicle:SetEngineOn`: start or stop vehicle `id`'s engine by the server's word, which its
    /// simulating game takes up. A locked engine is not started ([`Refusal::EngineLocked`]).
    pub(crate) fn set_engine_on(&mut self, id: EntityId, on: bool) -> Result<(), Refusal> {
        let vehicle = self.vehicle_state(id).ok_or(Refusal::Unknown)?;
        if on && vehicle.engine_locked {
            return Err(Refusal::EngineLocked);
        }
        self.entities.change(id, |body| {
            if on {
                body.flags |= status::ENGINE;
            } else {
                body.flags &= !status::ENGINE;
            }
        })
    }
}

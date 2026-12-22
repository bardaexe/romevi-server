// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Emergency vehicles (`vehicle:SetEmergency`): a resource marks a shared vehicle, and every
//! game's traffic gives way to it as to a car with its siren on. The mark is a flag of the
//! vehicle's detail (`romevi_session::entity::VehicleDetail::emergency`), which the views carry
//! to every game near, a game that joins later included; each game keeps it on its own copy.
//! It lives as long as the vehicle; nothing is ordered.
use romevi_session::entity::{Detail, EntityId, Kind, VehicleDetail};

use crate::world::World;
use crate::world::entities::Refusal;

impl<L> World<L> {
    /// Whether vehicle `id` is an emergency vehicle; none when there is no such vehicle.
    pub(crate) fn emergency_of(&self, id: EntityId) -> Option<bool> {
        self.entities
            .get(id)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.detail.vehicle_detail().emergency)
    }

    /// `vehicle:SetEmergency`: make vehicle `id` an emergency vehicle (`on`) or an ordinary one.
    /// The rest of its detail (radio, engine lock, dirt, plate) stays as it was.
    pub(crate) fn set_emergency(&mut self, id: EntityId, on: bool) -> Result<(), Refusal> {
        if self.emergency_of(id).is_none() {
            return Err(Refusal::Unknown);
        }
        self.entities.set_detail(id, |detail| {
            *detail = Detail::vehicle(VehicleDetail {
                emergency: on,
                ..detail.vehicle_detail()
            });
        })
    }
}

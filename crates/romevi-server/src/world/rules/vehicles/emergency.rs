// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Emergency vehicles (`vehicle:SetEmergency`): a resource marks a shared vehicle, and every
//! game's traffic gives way to it as to a car with its siren on. The mark is a flag of the
//! vehicle's detail (`romevi_session::entity::vehicle_flag::EMERGENCY`), which the views carry
//! to every game near, a game that joins later included; each game keeps it on its own copy.
//! It lives as long as the vehicle; nothing is ordered.
use romevi_session::entity::{Detail, EntityId, Kind, vehicle_flag};

use crate::world::World;
use crate::world::entities::Refusal;

impl<L> World<L> {
    /// Whether vehicle `id` is an emergency vehicle; none when there is no such vehicle.
    pub(crate) fn emergency_of(&self, id: EntityId) -> Option<bool> {
        self.entities
            .get(id)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.detail.vehicle_flags() & vehicle_flag::EMERGENCY != 0)
    }

    /// `vehicle:SetEmergency`: make vehicle `id` an emergency vehicle (`on`) or an ordinary one.
    /// Its radio stays as it was.
    pub(crate) fn set_emergency(&mut self, id: EntityId, on: bool) -> Result<(), Refusal> {
        if self.emergency_of(id).is_none() {
            return Err(Refusal::Unknown);
        }
        self.entities.set_detail(id, |detail| {
            let flags = detail.vehicle_flags();
            let flags = if on {
                flags | vehicle_flag::EMERGENCY
            } else {
                flags & !vehicle_flag::EMERGENCY
            };
            *detail = Detail::vehicle(detail.radio(), flags);
        })
    }
}

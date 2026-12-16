// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources do with entities: create, delete, read and change them, seat players, and
//! hurt or wreck vehicles by the server's word.
use romevi_session::entity::{Body, EntityId, Kind};

use crate::app::Hub;
use crate::world::entities::Refusal;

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
}

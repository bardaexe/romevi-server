// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' hooks: what each is told of a notice.
use serde_json::Value as Json;

use super::{EntityHooks, Notice};
use crate::app::Hub;

impl EntityHooks {
    /// The vehicles' hooks: the vehicle first, then who.
    pub(super) fn vehicle(&mut self, shared: Option<&Hub>, notice: Notice, player: Json) -> Option<Vec<Json>> {
        Some(match notice {
            Notice::EnteringVehicle { vehicle, seat } | Notice::LeftVehicle { vehicle, seat } => {
                vec![self.reference(shared, vehicle)?, player, seat]
            }
            Notice::EnteredVehicle {
                vehicle,
                seat,
                from,
            } => vec![self.reference(shared, vehicle)?, player, seat, from],
            Notice::PedLeftVehicle { vehicle, ped, seat } => vec![
                self.reference(shared, vehicle)?,
                self.reference(shared, ped)?,
                seat,
            ],
            Notice::VehicleDestroyed { vehicle } => vec![self.reference(shared, vehicle)?],
            Notice::PlateChanged {
                vehicle,
                plate,
                previous,
            } => vec![self.reference(shared, vehicle)?, plate, previous],
            Notice::ConditionChanged {
                vehicle,
                condition,
                previous,
            } => vec![self.reference(shared, vehicle)?, condition, previous],
            Notice::AlarmChanged {
                vehicle,
                on,
                reason,
            } => vec![self.reference(shared, vehicle)?, on, reason, player],
            _ => return None,
        })
    }
}

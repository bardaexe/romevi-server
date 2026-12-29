// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' hooks: what each is told of a notice.
use serde_json::Value as Json;

use super::{EntityHooks, Notice};
use crate::app::Hub;

impl EntityHooks {
    /// The vehicles' hooks: the vehicle first, then who.
    pub(super) fn vehicle(
        &mut self,
        shared: Option<&Hub>,
        notice: Notice,
        player: Json,
    ) -> Option<Vec<Json>> {
        Some(match notice {
            Notice::EnteringVehicle {
                vehicle,
                seat: what,
            }
            | Notice::LeftVehicle {
                vehicle,
                seat: what,
            }
            | Notice::FilledUp {
                vehicle,
                fill_up: what,
            } => {
                vec![self.reference(shared, vehicle)?, player, what]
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
            Notice::PartsChanged { vehicle, changes } => {
                vec![self.reference(shared, vehicle)?, player, changes]
            }
            Notice::PlateChanged {
                vehicle,
                plate: now,
                previous,
            }
            | Notice::ConditionChanged {
                vehicle,
                condition: now,
                previous,
            } => vec![self.reference(shared, vehicle)?, now, previous],
            Notice::AlarmChanged {
                vehicle,
                on,
                reason,
            } => vec![self.reference(shared, vehicle)?, on, reason, player],
            _ => return None,
        })
    }
}

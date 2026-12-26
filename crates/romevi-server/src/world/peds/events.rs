// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources hear of the entities they made, and of a ped's seat given up.
use romevi_session::entity::{EntityId, Kind};
use romevi_session::resource::Event;
use serde_json::json;

use super::CREATED;

/// A resource-made entity's creation event.
pub(crate) fn created(
    id: EntityId,
    kind: Kind,
    model: u64,
    resource: &str,
) -> Option<(u64, Event)> {
    Event::new(
        CREATED,
        vec![json!({
            "entity": id.get(),
            "kind": kind.name(),
            "model": model as i64,
            "creator": resource,
        })],
    )
    .ok()
    .map(|event| (0, event))
}

/// Resources hear a dead ped brought back to life as `romevi:pedRevived` `{ped}`.
pub(crate) fn revived(ped: EntityId) -> Option<(u64, Event)> {
    Event::new(super::PED_REVIVED, vec![json!({"ped": ped.get()})])
        .ok()
        .map(|event| (0, event))
}

/// Resources hear a ped's seat given up as `romevi:pedLeftVehicle` `{ped, vehicle, seat}`.
pub(crate) fn left_vehicle(ped: EntityId, vehicle: EntityId, seat: i8) -> Option<(u64, Event)> {
    Event::new(
        super::PED_LEFT_VEHICLE,
        vec![json!({"ped": ped.get(), "vehicle": vehicle.get(), "seat": seat})],
    )
    .ok()
    .map(|event| (0, event))
}

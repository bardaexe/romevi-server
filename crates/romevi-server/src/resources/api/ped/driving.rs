// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The driving orders' arguments (`ped:Drive`, `ped:DriveTo`): the vehicle is the one whose
//! wheel the ped holds, the speed and stop range the script's or the session's defaults.

use romevi_script::mlua::Value;
use romevi_session::DRIVER;
use romevi_session::entity::{EntityId, Task};

use crate::app::Hub;
use crate::world::entities::{Refusal, holder};

/// The driving task named `name` for ped `ped` from the order's `args`: `drive` (speed?) or
/// `driveTo` (x, y, z, speed?, stop range?). `Err` when the ped is not at a wheel; `Ok(None)`
/// for a value out of its bounds or a point off the map.
pub(super) fn task(
    hub: &Hub,
    ped: EntityId,
    name: &str,
    args: &[Value],
) -> Result<Option<Task>, Refusal> {
    let vehicle = match hub.vehicle_of(holder(ped)) {
        Some((vehicle, DRIVER)) => vehicle,
        _ => return Err(Refusal::NotDriving),
    };
    Ok(match name {
        "drive" => Task::drive(vehicle, optional(args, 0)),
        _ => Task::drive_to(
            vehicle,
            [0, 1, 2].map(|i| optional(args, i).unwrap_or(f32::NAN)),
            optional(args, 3),
            optional(args, 4),
        ),
    })
}

/// Argument `i` as a number, none when it is nil or not one.
fn optional(args: &[Value], i: usize) -> Option<f32> {
    match args.get(i) {
        Some(Value::Integer(n)) => Some(*n as f32),
        Some(Value::Number(n)) => Some(*n as f32),
        _ => None,
    }
}

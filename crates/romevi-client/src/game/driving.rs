// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped at the wheel told to drive, with the game's own driving tasks.

use serde_json::json;

use crate::game::{Game, entity as handle, motion, native};

/// The driving style a driver is told: the game's ordinary careful driving, 786603.
pub(crate) const CAREFUL_STYLE: u32 = 786_603;

/// `ped`, at the wheel of `vehicle`, drives about at `speed` (metres a second): whether the
/// game took the task.
pub(crate) fn drive_about(game: &Game, ped: u128, vehicle: u128, speed: f32) -> bool {
    game.run(
        native!("TASK_VEHICLE_DRIVE_WANDER"),
        &[
            handle(ped),
            handle(vehicle),
            json!(speed),
            json!(CAREFUL_STYLE),
            json!(false),
        ],
    )
}

/// The driver at the wheel of `vehicle` drives it to `to` at `speed` (metres a second) and stops
/// within `stop` metres of it (`_TASK_VEHICLE_DRIVE_TO_POINT_2`, which takes the vehicle, not its
/// driver; the game uses at least 2.5 m of the range).
pub(crate) fn drive_to(game: &Game, vehicle: u128, to: [f32; 3], speed: f32, stop: f32) -> bool {
    game.run(
        native!("_TASK_VEHICLE_DRIVE_TO_POINT_2"),
        &[
            handle(vehicle),
            motion::vector(to),
            json!(speed),
            json!(stop),
            json!(CAREFUL_STYLE),
        ],
    )
}

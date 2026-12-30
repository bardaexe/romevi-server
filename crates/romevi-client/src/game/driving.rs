// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped at the wheel told to drive, with the game's own driving tasks.

use serde_json::json;

use crate::game::{Game, entity as handle, native};

/// The driving style a driver is told: the game's ordinary careful driving, 786603.
pub(crate) const CAREFUL_STYLE: u32 = 786_603;

/// `ped`, at the wheel of `vehicle`, drives about at `speed` (metres a second).
pub(crate) fn drive_about(game: &Game, ped: u128, vehicle: u128, speed: f32) {
    game.run(
        native!("TASK_VEHICLE_DRIVE_WANDER"),
        &[
            handle(ped),
            handle(vehicle),
            json!(speed),
            json!(CAREFUL_STYLE),
            json!(false),
        ],
    );
}

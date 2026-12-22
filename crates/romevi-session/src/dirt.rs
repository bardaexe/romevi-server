// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's dirt as the views carry it (protocol 29, [`crate::entity::VehicleDetail::dirt`]):
//! in steps of 1/[`DIRT_STEPS`] of the game's level, which runs from 0.0 (clean) to 1.0.

/// The steps a vehicle's dirt is carried in: 0 clean, this the dirtiest the game has (its level
/// 1.0, `docs/design/NATIVES-TRACED.md`, "Dirt"). One step is 0.005.
pub const DIRT_STEPS: u8 = 200;

/// The game's dirt level (0.0 to 1.0) of `steps` (at most [`DIRT_STEPS`]).
pub fn dirt_level(steps: u8) -> f32 {
    f32::from(steps.min(DIRT_STEPS)) / f32::from(DIRT_STEPS)
}

/// The steps nearest the game's dirt level `level`, clamped to 0 to [`DIRT_STEPS`] (a level that
/// is not a number is clean).
pub fn dirt_steps(level: f32) -> u8 {
    if level.is_nan() {
        return 0;
    }
    (level.clamp(0.0, 1.0) * f32::from(DIRT_STEPS)).round() as u8
}

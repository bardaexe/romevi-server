// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is in a vehicle's tank as the views carry it (protocol 42,
//! [`crate::entity::VehicleDetail::fuel`]): in steps of 1/[`FUEL_STEPS`] of its room.

/// The steps a tank's level is carried in: 0 empty, this full. One step is 0.005.
pub const FUEL_STEPS: u8 = 200;

/// The most a vehicle's tanks hold together, in litres: ten times the largest seen in the game.
pub const MAX_TANK_LITRES: u16 = 5000;

/// How full a tank of `steps` (at most [`FUEL_STEPS`]) is, 0.0 to 1.0.
pub fn fuel_level(steps: u8) -> f32 {
    f32::from(steps.min(FUEL_STEPS)) / f32::from(FUEL_STEPS)
}

/// The steps nearest `level`; none for one no tank has.
pub fn fuel_steps(level: f32) -> Option<u8> {
    (0.0..=1.0)
        .contains(&level)
        .then(|| (level * f32::from(FUEL_STEPS)).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_is_read_back_and_odd_levels_are_none() {
        for steps in 0..=FUEL_STEPS {
            assert_eq!(fuel_steps(fuel_level(steps)), Some(steps));
        }
        for odd in [-0.1, 1.1, f32::NAN, f32::INFINITY] {
            assert_eq!(fuel_steps(odd), None, "{odd}");
        }
    }
}

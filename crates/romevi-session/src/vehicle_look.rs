// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's look (protocol 20): a version of its model (the game's preset, which brings its
//! own kit: a police or a taxi version, for example) and the parts fitted on it (paint, liveries,
//! wheels, body parts: each the 32-bit hash of one of the game's vehicle mod items). The server
//! keeps the look a resource gave a shared vehicle and tells every game
//! ([`crate::Order::VehicleLooks`]); each game fits it on its copy.
//!
//! The protocol checks the shape only ([`VehicleLook::check`]): which parts a model takes is the
//! game's own catalog's to say, and a game fits only the parts its catalog knows.

use serde::{Deserialize, Serialize};

/// The most parts one look fits.
pub const MAX_VEHICLE_LOOK_PARTS: usize = 256;

/// A version and the parts fitted on it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VehicleLook {
    /// The version's hash; 0 keeps the version the vehicle has.
    pub preset: u32,
    /// The parts, in the order they go on.
    pub parts: Vec<u32>,
}

/// Why a vehicle look is no look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum VehicleLookProblem {
    #[error("a vehicle look needs a version or a part")]
    Empty,
    #[error("a vehicle look has at most {MAX_VEHICLE_LOOK_PARTS} parts; this one has {0}")]
    TooManyParts(usize),
    #[error("a part of a vehicle look is never 0")]
    ZeroPart,
    #[error("part {0:08X} is in the vehicle look twice")]
    PartTwice(u32),
}

impl VehicleLook {
    pub fn new(preset: u32, parts: Vec<u32>) -> Self {
        Self { preset, parts }
    }

    /// Whether this is a look: a version or a part, at most [`MAX_VEHICLE_LOOK_PARTS`] parts,
    /// none 0, none twice.
    pub fn check(&self) -> Result<(), VehicleLookProblem> {
        if self.preset == 0 && self.parts.is_empty() {
            return Err(VehicleLookProblem::Empty);
        }
        if self.parts.len() > MAX_VEHICLE_LOOK_PARTS {
            return Err(VehicleLookProblem::TooManyParts(self.parts.len()));
        }
        for (index, part) in self.parts.iter().enumerate() {
            if *part == 0 {
                return Err(VehicleLookProblem::ZeroPart);
            }
            if self.parts[..index].contains(part) {
                return Err(VehicleLookProblem::PartTwice(*part));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vehicle_look_is_a_version_or_parts_each_once() {
        assert_eq!(VehicleLook::new(7, vec![]).check(), Ok(()));
        assert_eq!(VehicleLook::new(0, vec![1, 2]).check(), Ok(()));
        assert_eq!(
            VehicleLook::new(0, vec![]).check(),
            Err(VehicleLookProblem::Empty)
        );
        let full: Vec<u32> = (1..=MAX_VEHICLE_LOOK_PARTS as u32).collect();
        assert_eq!(VehicleLook::new(0, full.clone()).check(), Ok(()));
        let mut over = full;
        over.push(u32::MAX);
        assert_eq!(
            VehicleLook::new(0, over).check(),
            Err(VehicleLookProblem::TooManyParts(MAX_VEHICLE_LOOK_PARTS + 1))
        );
        assert_eq!(
            VehicleLook::new(1, vec![3, 0]).check(),
            Err(VehicleLookProblem::ZeroPart)
        );
        assert_eq!(
            VehicleLook::new(1, vec![3, 4, 3]).check(),
            Err(VehicleLookProblem::PartTwice(3))
        );
    }
}

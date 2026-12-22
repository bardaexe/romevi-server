// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An object of the game's own map (a display case, a till, a crate) that is broken or looted
//! (protocol 32). It has no id: it is named by its model and the place it stands in the map,
//! which every game's map gives as the same floats. A game reports one that turned broken or
//! looted near its player (the packet `map.object`); the server keeps it and orders the games
//! near it to give their own object of that model at that place the same state (the order
//! `mapObjects`), and state 0 puts an object back whole.

use serde::{Deserialize, Serialize};

/// The bits of a map object's state; 0 is whole.
pub mod map_object_state {
    /// Broken: its glass or parts are smashed.
    pub const BROKEN: u8 = 1;
    /// Looted: what it held was taken.
    pub const LOOTED: u8 = 2;
    /// Every bit a state may have.
    pub const KNOWN: u8 = BROKEN | LOOTED;
}

/// The most map objects one `mapObjects` order carries.
pub const MAX_MAP_OBJECTS: usize = 64;

/// A map object and its state: the 64-bit model key, where it stands in the map, and the bits
/// of [`map_object_state`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapObject {
    pub model: u64,
    pub position: [f32; 3],
    pub state: u8,
}

impl MapObject {
    /// Whether it is well formed: a model, a position of finite numbers and no unknown bit.
    pub fn valid(&self) -> bool {
        self.model != 0
            && self.position.iter().all(|n| n.is_finite())
            && self.state & !map_object_state::KNOWN == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_object_is_valid_with_a_model_a_finite_place_and_known_bits() {
        let case = MapObject {
            model: 0xF00D_0000_0000_BEEF,
            position: [12.5, -40.25, 30.0],
            state: map_object_state::BROKEN | map_object_state::LOOTED,
        };
        assert!(case.valid());
        assert!(MapObject { state: 0, ..case }.valid());
        assert!(!MapObject { model: 0, ..case }.valid());
        assert!(!MapObject { state: 4, ..case }.valid());
        assert!(
            !MapObject {
                position: [f32::NAN, 0.0, 0.0],
                ..case
            }
            .valid()
        );
        assert!(
            !MapObject {
                position: [0.0, f32::INFINITY, 0.0],
                ..case
            }
            .valid()
        );
    }
}

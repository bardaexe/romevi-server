// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a simulating game takes up of the server's body at a new generation (protocol 31): the
//! parts, as bits, and [`Take`], the parts and the doors a view names.

use super::door;

/// Where it is.
pub const POSITION: u8 = 1 << 0;
/// Its heading.
pub const HEADING: u8 = 1 << 1;
/// Its pitch and roll (a ped stays upright and takes only its heading).
pub const TILT: u8 = 1 << 2;
/// Its velocity.
pub const VELOCITY: u8 = 1 << 3;
/// A vehicle's engine health; a ped's health.
pub const ENGINE_HEALTH: u8 = 1 << 4;
/// A vehicle's body health; a ped's armour.
pub const BODY_HEALTH: u8 = 1 << 5;
/// Whether a vehicle's engine runs.
pub const ENGINE: u8 = 1 << 6;
/// Every part this protocol knows.
pub const ALL: u8 = (1 << 7) - 1;

/// What a simulating game takes up of the server's body when the generation it simulates rises
/// (protocol 31): all of it when the entity is handed to it, otherwise only what the server
/// changed since the game last reported, so the rest of its own simulation goes on (a car
/// whose door a resource opens at speed is not set back to where the server last had it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Take {
    /// The parts, as this module's bits ([`POSITION`] and the others).
    pub parts: u8,
    /// The doors whose being open or shut it takes up, as [`door`] bits.
    pub doors: u8,
}

impl Take {
    /// Nothing to take up.
    pub const NONE: Self = Self { parts: 0, doors: 0 };
    /// The whole body: a new simulator starts from the server's state.
    pub const ALL: Self = Self {
        parts: ALL,
        doors: door::KNOWN,
    };

    /// These parts ([`POSITION`] and the others).
    pub const fn parts(parts: u8) -> Self {
        Self { parts, doors: 0 }
    }

    /// These [`door`]s.
    pub const fn doors(doors: u8) -> Self {
        Self { parts: 0, doors }
    }

    /// Both this and `other`.
    pub const fn with(self, other: Self) -> Self {
        Self {
            parts: self.parts | other.parts,
            doors: self.doors | other.doors,
        }
    }

    /// Whether it takes `part` (one of this module's bits) up.
    pub const fn has(self, part: u8) -> bool {
        self.parts & part != 0
    }

    /// Only parts and doors this protocol knows.
    pub const fn valid(self) -> bool {
        self.parts & !ALL == 0 && self.doors & !door::KNOWN == 0
    }
}

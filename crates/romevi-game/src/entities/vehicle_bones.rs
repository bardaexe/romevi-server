// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a vehicle's model has its bone table, read from the game's memory without calling the
//! game. The window natives (`IS_VEHICLE_WINDOW_INTACT`, `SMASH_VEHICLE_WINDOW`,
//! `REMOVE_VEHICLE_WINDOW`) look a window's bone up in it, and the game ends when a car exists
//! while its model's table is not there yet (seen right after a long teleport): such a car's
//! windows are left alone until it is.
//!
//! What is known of this build, and what still needs confirming in the game:
//!
//! - **An entity's archetype** is at [`ENTITY_ARCHETYPE`] (the map's objects read it there,
//!   [`super::map_objects::field::ARCHETYPE`], confirmed in a dump for every object; a vehicle is
//!   taken to have it at the same place).
//! - **A vehicle model's bone table** is the pointer at [`BONE_TABLE`] of its archetype: 0 while
//!   it is not loaded. Not confirmed in this build yet.
//!
//! Every read goes through [`Memory`] (the runtime's guarded read in the game): a pointer that
//! cannot be read says nothing ([`None`]), and only a table read as 0 holds a car back, so a
//! wrong offset leaves the windows to the game as before rather than end it.

use crate::hooks::decode::Memory;
use crate::image::HEAP;

/// An entity's archetype pointer: the same field as the map objects'
/// ([`super::map_objects::field::ARCHETYPE`]); for a vehicle still to be confirmed in the game.
pub const ENTITY_ARCHETYPE: u64 = super::map_objects::field::ARCHETYPE;
/// A vehicle archetype's bone table pointer, 0 while the model's table is not loaded. Taken from
/// notes on this build's `IS_VEHICLE_WINDOW_INTACT` (`+0x4A8ABD0`), which reads it before a
/// window's bone; still to be confirmed in the game.
pub const BONE_TABLE: u64 = 0xF8;

/// Whether the vehicle at `vehicle` (its entity's address) has its model's bone table: false
/// when the archetype or the table reads as 0, none when a pointer cannot be read or does not
/// point into the heap.
pub fn bones_loaded(memory: &impl Memory, vehicle: u64) -> Option<bool> {
    if !HEAP.contains(&vehicle) {
        return None;
    }
    let archetype = memory.u64(vehicle + ENTITY_ARCHETYPE)?;
    if archetype == 0 {
        return Some(false);
    }
    if !HEAP.contains(&archetype) {
        return None;
    }
    Some(memory.u64(archetype + BONE_TABLE)? != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;

    const VEHICLE: u64 = 0x70_0000;
    const ARCHETYPE: u64 = 0x80_0000;
    const TABLE: u64 = 0x90_0000;

    /// A vehicle whose archetype pointer is `archetype`, and an archetype whose table is `table`.
    fn car(archetype: u64, table: u64) -> Blocks {
        let mut memory = Blocks::default();
        memory.block(VEHICLE, 0x100);
        memory.block(ARCHETYPE, 0x100);
        memory.put(VEHICLE + ENTITY_ARCHETYPE, &archetype.to_le_bytes());
        memory.put(ARCHETYPE + BONE_TABLE, &table.to_le_bytes());
        memory
    }

    #[test]
    fn a_model_with_its_table_is_loaded() {
        assert_eq!(bones_loaded(&car(ARCHETYPE, TABLE), VEHICLE), Some(true));
    }

    #[test]
    fn a_table_or_archetype_read_as_zero_is_not_loaded() {
        assert_eq!(bones_loaded(&car(ARCHETYPE, 0), VEHICLE), Some(false));
        assert_eq!(bones_loaded(&car(0, TABLE), VEHICLE), Some(false));
    }

    #[test]
    fn what_cannot_be_read_says_nothing() {
        // The archetype points where nothing can be read, or out of the heap.
        assert_eq!(bones_loaded(&car(0x7777_0000, TABLE), VEHICLE), None);
        assert_eq!(bones_loaded(&car(u64::MAX, TABLE), VEHICLE), None);
        // The vehicle itself is not readable, or is no heap address.
        assert_eq!(bones_loaded(&car(ARCHETYPE, TABLE), 0x6000_0000), None);
        assert_eq!(bones_loaded(&car(ARCHETYPE, TABLE), 0), None);
    }
}

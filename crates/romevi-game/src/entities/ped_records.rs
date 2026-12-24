// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the game keeps a health record for a person. It makes one when it is first needed, through
//! the maker `+0x52A0C0`, which has several ways to refuse, and its natives read the missing record all
//! the same. Which of them refuses for people of the game's own streets is not known: the first marks
//! it asks for (`+0x4EF4040`) were not set on any of 27 found so.

use super::pools::{self, PED, field};
use crate::hooks::decode::Memory;

/// The byte of a type's block that names the column of its health records: read by the game's lookup
/// `+0x5049640` (`movzx r8d, byte [rdx+0x4D]`).
const HEALTH_COLUMN: u64 = 0x4D;
/// Whether the game keeps a health record for the person at `address`, through the table of components
/// at `table` ([`crate::hooks::sites::COMPONENTS`]); `None` when it is no person or cannot be read.
pub fn has_health(memory: &impl Memory, table: u64, address: u64) -> Option<bool> {
    if memory.u8(address + field::KIND)? != PED {
        return None;
    }
    let handle = memory.u32(address + field::HANDLE)?;
    Some(pools::component(memory, table, handle, HEALTH_COLUMN).is_some())
}

#[cfg(test)]
mod tests {
    use super::super::pools::component;
    use super::super::pools::tests::{COMPONENTS, PEDS, STRIDE, VEHICLES, world};
    use super::*;
    use crate::hooks::decode::tests::Blocks;

    const TYPE_BLOCK: u64 = COMPONENTS + PED as u64 * component::TYPE_BLOCK;
    const INDICES: u64 = 0x70_0000;
    const STORES: u64 = 0x71_0000;
    const HEALTH_STORE: u64 = 0x72_0000;
    /// The test's table: two columns a person, health records in the second.
    const COLUMNS: u64 = 2;
    const HEALTH: u64 = 1;
    const ENTRY: u64 = 0x40;
    /// The person with a health record, and the one with none.
    const WHOLE: u64 = 2;
    const BARE: u64 = 3;

    fn people() -> Blocks {
        let mut m = world();
        m.block(INDICES, 0x100);
        m.block(STORES, 0x100);
        m.put(
            TYPE_BLOCK + component::COLUMNS,
            &(COLUMNS as u32).to_le_bytes(),
        );
        m.put(TYPE_BLOCK + component::INDICES, &INDICES.to_le_bytes());
        m.put(TYPE_BLOCK + component::STORES, &STORES.to_le_bytes());
        m.put(TYPE_BLOCK + HEALTH_COLUMN, &[HEALTH as u8]);
        for (slot, index) in [(WHOLE, 0), (BARE, component::NO_INDEX)] {
            let cell = INDICES + (slot * COLUMNS + HEALTH) * 2;
            m.put(cell, &index.to_le_bytes());
        }
        let store = STORES + HEALTH * component::STORE_BYTES;
        m.put(store, &HEALTH_STORE.to_le_bytes());
        m.put(store + component::STORE_STRIDE, &ENTRY.to_le_bytes());
        m
    }

    #[test]
    fn a_person_has_a_health_record_or_none_and_a_car_is_no_person() {
        let m = people();
        let of = |address| has_health(&m, COMPONENTS, address);
        assert_eq!(of(PEDS + WHOLE * STRIDE), Some(true));
        assert_eq!(of(PEDS + BARE * STRIDE), Some(false));
        assert_eq!(of(VEHICLES + STRIDE), None);
    }
}

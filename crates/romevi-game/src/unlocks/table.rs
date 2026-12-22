// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's table of unlocks, read only, for the development probe: an open-addressed hash
//! table of `{u32 id, u32, u64 pointer to its flags byte}`, an empty slot's id being 0. A table
//! that does not read as expected (a capacity that is no power of two or out of reason, a count
//! above it) is not this build's and gives nothing.

use crate::image::{Image, plausible};

/// The pointer to the table's object (`UNLOCK_IS_UNLOCKED`'s worker loads it at `+0x1500396`).
const TABLE: u64 = 0xA92_2F90;
/// In the object: the capacity and the count (u32 each), and the pointer to the slots.
const CAPACITY: u64 = 0x00;
const COUNT: u64 = 0x04;
const SLOTS: u64 = 0x08;
/// Bytes of a slot, and where in it the pointer to the flags is.
const SLOT: usize = 16;
const FLAGS_AT: usize = 8;
/// More slots than this is not the table (it had 65,536 for 28,028 unlocks when measured).
const MOST_SLOTS: u32 = 1 << 20;
/// Slots read at once: 64 KiB.
const SLOTS_AT_ONCE: usize = 4096;

/// One unlock: its id, and its flags as the game has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub flags: u8,
}

/// Whether a capacity and a count read as the table's.
fn reasonable(capacity: u32, count: u32) -> bool {
    capacity.is_power_of_two() && capacity <= MOST_SLOTS && count <= capacity
}

/// The used slots of `block`: each id with the address of its flags.
fn used(block: &[u8]) -> impl Iterator<Item = (u32, u64)> {
    block.as_chunks::<SLOT>().0.iter().filter_map(|slot| {
        let id = u32::from_le_bytes(slot[..4].try_into().expect("4 bytes"));
        let flags = u64::from_le_bytes(slot[FLAGS_AT..].try_into().expect("8 bytes"));
        (id != 0).then_some((id, flags))
    })
}

/// Every unlock of the game; `None` when the table is not there or does not read as this
/// build's. It takes the game's frame a moment: for the probe only.
pub fn entries(image: &Image) -> Option<Vec<Entry>> {
    let table = image
        .read_u64(image.at(TABLE))
        .filter(|&at| plausible(at))?;
    let capacity = image.read_u32(table + CAPACITY)?;
    let count = image.read_u32(table + COUNT)?;
    let slots = image.read_u64(table + SLOTS)?;
    if !reasonable(capacity, count) || !plausible(slots) {
        return None;
    }
    let mut found = Vec::with_capacity(count as usize);
    let mut block = vec![0; SLOTS_AT_ONCE * SLOT];
    for first in (0..capacity as usize).step_by(SLOTS_AT_ONCE) {
        let length = (capacity as usize - first).min(SLOTS_AT_ONCE) * SLOT;
        let block = &mut block[..length];
        if !image.read_into(slots + (first * SLOT) as u64, block) {
            return None;
        }
        for (id, at) in used(block) {
            let [flags] = image.read::<1>(at)?;
            found.push(Entry { id, flags });
        }
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counts_must_read_as_the_table() {
        assert!(reasonable(65_536, 28_028) && reasonable(16, 0) && reasonable(16, 16));
        assert!(!reasonable(16, 17));
        assert!(!reasonable(0, 0));
        assert!(!reasonable(65_535, 3));
        assert!(!reasonable(MOST_SLOTS * 2, 3));
        const { assert!(TABLE + 8 <= crate::image::MIN_IMAGE_SIZE) };
    }

    #[test]
    fn empty_slots_are_passed_over() {
        let slot = |id: u32, at: u64| {
            let mut bytes = [0u8; SLOT];
            bytes[..4].copy_from_slice(&id.to_le_bytes());
            bytes[FLAGS_AT..].copy_from_slice(&at.to_le_bytes());
            bytes
        };
        let block = [slot(7, 0x1_0001), slot(0, 0), slot(9, 0x1_0002)].concat();
        assert_eq!(
            used(&block).collect::<Vec<_>>(),
            [(7, 0x1_0001), (9, 0x1_0002)]
        );
    }
}

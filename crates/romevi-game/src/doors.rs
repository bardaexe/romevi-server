// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's doors and which of them are locked, read only.
//!
//! The game keeps its doors in a map at [`MAP`]: a u32 group count, the groups' pointer at
//! [`GROUPS`]. A group ([`GROUP_BYTES`]) is [`SLOTS`] control bytes (bit 7 set: the slot is
//! empty), then [`SLOTS`] slots of `{u64 hash, u64 record}`. A record has the vtable
//! [`RECORD_VTABLE`], its door's hash at [`RECORD_HASH`] (what `_GET_DOOR_FROM_HASH` answers, and
//! what the door natives take) and its flags at [`RECORD_FLAGS`], bit 0 locked.
//!
//! The game works those flags out from thirteen layers of (mask, value) at record `+0x40 + 8 *
//! layer`, the highest layer that has a bit deciding it, so writing them does not last. The
//! scripts' layer is 4: `_SET_DOOR_FLAG_ENABLED` with [`LOCKED_FLAG`] sets the locked bit there
//! (its worker `+0x3CDE210` hands layer 4 on at `+0x3CDE392`; `+0x30AA6B0` makes the flag bit
//! 0). In the memory of a running game 373 of 411 locked doors were locked by lower layers.
//!
//! The pass reads the map: at most [`MAX_DOOR_GROUPS`] groups, every record's vtable checked.

use crate::hooks::decode::Memory;
use crate::image::{HEAP, Image};

/// The door map.
pub const MAP: u64 = 0x7C2_2880;
/// Where the map keeps its groups' pointer (its group count is the u32 at 0).
pub const GROUPS: u64 = 0x8;
/// Slots per group, and a group's bytes: the control bytes, then the slots.
pub const SLOTS: u64 = 16;
const SLOT_BYTES: u64 = 16;
pub const GROUP_BYTES: u64 = SLOTS + SLOTS * SLOT_BYTES;
/// A control byte with this bit set is an empty slot.
const EMPTY: u8 = 0x80;
/// Where a slot keeps its record.
const SLOT_RECORD: u64 = 8;
/// A door record: its vtable, its door's hash and its flags.
pub const RECORD_VTABLE: u64 = 0x633_F2B0;
pub const RECORD_HASH: u64 = 0x10;
pub const RECORD_FLAGS: u64 = 0x34;
/// The flag of a locked door, as a record keeps it.
pub const LOCKED: u32 = 1;
/// The same flag as the door natives take it.
pub const LOCKED_FLAG: i64 = 0x10;
/// The most groups read: the dump had 128.
pub const MAX_DOOR_GROUPS: u32 = 4096;

/// What one pass found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pass {
    /// The locked doors to open, by their hash.
    pub open: Vec<u64>,
    /// Doors in the map.
    pub doors: usize,
    /// Locked doors, the kept ones among them.
    pub locked: usize,
    pub kept: usize,
}

/// Read the map at `map` (the vtable of a record `vtable`); the locked doors whose hash `keep`
/// does not keep go to [`Pass::open`]. `None` when the map is not laid out as expected.
pub fn pass(
    memory: &impl Memory,
    map: u64,
    vtable: u64,
    keep: impl Fn(u64) -> bool,
) -> Option<Pass> {
    let count = memory.u32(map)?;
    if count > MAX_DOOR_GROUPS {
        return None;
    }
    let groups = memory.u64(map + GROUPS)?;
    if count > 0 && !HEAP.contains(&groups) {
        return None;
    }
    let mut found = Pass::default();
    for group in 0..u64::from(count) {
        let at = groups + group * GROUP_BYTES;
        let control = memory.bytes::<{ SLOTS as usize }>(at)?;
        for (slot, byte) in control.into_iter().enumerate() {
            if byte & EMPTY != 0 {
                continue;
            }
            let slot = at + SLOTS + slot as u64 * SLOT_BYTES;
            let Some(record) = memory
                .u64(slot + SLOT_RECORD)
                .filter(|at| HEAP.contains(at))
            else {
                continue;
            };
            if memory.u64(record) != Some(vtable) {
                continue;
            }
            let (Some(hash), Some(flags)) = (
                memory.u64(record + RECORD_HASH),
                memory.u32(record + RECORD_FLAGS),
            ) else {
                continue;
            };
            found.doors += 1;
            if flags & LOCKED == 0 {
                continue;
            }
            found.locked += 1;
            if keep(hash) {
                found.kept += 1;
            } else {
                found.open.push(hash);
            }
        }
    }
    Some(found)
}

/// The pass over the game's own doors; `None` when the map is not as expected.
pub fn read(image: &Image, keep: impl Fn(u64) -> bool) -> Option<Pass> {
    pass(image, image.at(MAP), image.at(RECORD_VTABLE), keep)
}

/// How many of the game's doors are locked now, when the map is as expected.
pub fn locked(image: &Image) -> Option<usize> {
    read(image, |_| true).map(|found| found.locked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const VTABLE: u64 = 0x1_4633_F2B0;
    const MAP_AT: u64 = 0x10_0000;
    const GROUPS_AT: u64 = 0x20_0000;
    const RECORDS_AT: u64 = 0x30_0000;
    const RECORD_SIZE: u64 = 0x40;

    #[derive(Default)]
    struct Fake(BTreeMap<u64, u8>);

    impl Fake {
        fn put(&mut self, at: u64, bytes: &[u8]) {
            for (index, byte) in bytes.iter().enumerate() {
                self.0.insert(at + index as u64, *byte);
            }
        }
    }

    impl Memory for Fake {
        fn read_into(&self, address: u64, out: &mut [u8]) -> bool {
            for (index, byte) in out.iter_mut().enumerate() {
                let Some(found) = self.0.get(&(address + index as u64)) else {
                    return false;
                };
                *byte = *found;
            }
            true
        }
    }

    /// A map of one group: doors `(slot, hash, locked)`; slot 15 holds a record of another type.
    fn map(doors: &[(u64, u64, bool)]) -> Fake {
        let mut fake = Fake::default();
        fake.put(MAP_AT, &1u32.to_le_bytes());
        fake.put(MAP_AT + GROUPS, &GROUPS_AT.to_le_bytes());
        fake.put(GROUPS_AT, &[EMPTY; SLOTS as usize]);
        for &(slot, hash, locked) in doors.iter().chain([&(15, 99, true)]) {
            let record = RECORDS_AT + slot * RECORD_SIZE;
            fake.put(GROUPS_AT + slot, &[0x12]);
            let at = GROUPS_AT + SLOTS + slot * SLOT_BYTES;
            fake.put(at, &hash.to_le_bytes());
            fake.put(at + SLOT_RECORD, &record.to_le_bytes());
            let vtable = if slot == 15 { VTABLE + 8 } else { VTABLE };
            fake.put(record, &vtable.to_le_bytes());
            fake.put(record + RECORD_HASH, &hash.to_le_bytes());
            fake.put(
                record + RECORD_FLAGS,
                &(0x40 | u32::from(locked)).to_le_bytes(),
            );
        }
        fake
    }

    #[test]
    fn locked_doors_open_but_the_servers_stay() {
        let fake = map(&[(0, 11, true), (3, 22, false), (7, 33, true)]);
        let found = pass(&fake, MAP_AT, VTABLE, |hash| hash == 33).unwrap();
        assert_eq!(found.doors, 3, "the record of another type is not a door");
        assert_eq!((found.locked, found.kept), (2, 1));
        assert_eq!(found.open, [11]);
    }

    #[test]
    fn a_map_not_as_expected_is_left() {
        let mut fake = map(&[(0, 11, true)]);
        fake.put(MAP_AT, &(MAX_DOOR_GROUPS + 1).to_le_bytes());
        assert_eq!(pass(&fake, MAP_AT, VTABLE, |_| false), None);
        let mut fake = map(&[(0, 11, true)]);
        fake.put(MAP_AT + GROUPS, &0u64.to_le_bytes());
        assert_eq!(pass(&fake, MAP_AT, VTABLE, |_| false), None);
    }
}

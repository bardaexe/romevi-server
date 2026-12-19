// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The list of attachment keys `_ADD_WEAPON_OBJECT_COMPONENTS` and
//! `_REMOVE_WEAPON_OBJECT_COMPONENTS` take by pointer: the script machine's array object, of
//! which their handler (`+0x4ABDAB0`, build 1.0.2.1) reads the item count, the item size and the
//! items, and nothing else. The framework fills a buffer in that layout.

/// Where the handler reads the number of items (`u32`).
pub const ARRAY_COUNT: usize = 0x08;
/// Where the handler reads one item's size in bytes (`u32`): the step from item to item.
pub const ARRAY_ITEM_SIZE: usize = 0x10;
/// Where the items start; the handler takes the first `u32` of each as an attachment's key.
pub const ARRAY_ITEMS: usize = 0x28;
/// One item: the key alone.
pub const ITEM_SIZE: usize = 4;
/// The most keys one call takes: the handler's request holds 0x28 keys to add (and as many to
/// take off), and drops the rest.
pub const MAX_ITEMS: usize = 0x28;

/// The whole buffer: the header and [`MAX_ITEMS`] keys.
const LIST_BYTES: usize = ARRAY_ITEMS + MAX_ITEMS * ITEM_SIZE;

/// A list of at most [`MAX_ITEMS`] attachment keys, laid out as the game reads it, on an
/// eight-byte boundary as a game object is. Its address ([`AttachmentList::address`]) is what the
/// natives take.
#[repr(C, align(8))]
pub struct AttachmentList {
    bytes: [u8; LIST_BYTES],
}

impl AttachmentList {
    /// The list of `keys`: the first [`MAX_ITEMS`] of them.
    pub fn new(keys: &[u32]) -> Self {
        let keys = &keys[..keys.len().min(MAX_ITEMS)];
        let mut list = Self {
            bytes: [0; LIST_BYTES],
        };
        list.write(ARRAY_COUNT, keys.len() as u32);
        list.write(ARRAY_ITEM_SIZE, ITEM_SIZE as u32);
        for (index, key) in keys.iter().enumerate() {
            list.write(ARRAY_ITEMS + index * ITEM_SIZE, *key);
        }
        list
    }

    fn write(&mut self, at: usize, value: u32) {
        self.bytes[at..at + size_of::<u32>()].copy_from_slice(&value.to_le_bytes());
    }

    /// The `u32` at byte `at`, as the game reads it.
    pub fn read(&self, at: usize) -> u32 {
        let mut value = [0; size_of::<u32>()];
        value.copy_from_slice(&self.bytes[at..at + size_of::<u32>()]);
        u32::from_le_bytes(value)
    }

    /// The list's address, for a native's pointer cell. It stays valid while the list lives and
    /// does not move.
    pub fn address(&mut self) -> u64 {
        self.bytes.as_mut_ptr() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_laid_out_as_the_handler_reads_it() {
        let list = AttachmentList::new(&[0x1111_1111, 0xFFFF_FFFE]);
        assert_eq!(list.read(ARRAY_COUNT), 2);
        assert_eq!(list.read(ARRAY_ITEM_SIZE), ITEM_SIZE as u32);
        assert_eq!(list.read(ARRAY_ITEMS), 0x1111_1111);
        assert_eq!(list.read(ARRAY_ITEMS + ITEM_SIZE), 0xFFFF_FFFE);
        assert_eq!(size_of::<AttachmentList>(), 0x28 + 0x28 * 4);
    }

    #[test]
    fn a_list_takes_the_first_forty_keys() {
        let keys: Vec<u32> = (1..=50).collect();
        let list = AttachmentList::new(&keys);
        assert_eq!(list.read(ARRAY_COUNT), MAX_ITEMS as u32);
        assert_eq!(list.read(ARRAY_ITEMS + (MAX_ITEMS - 1) * ITEM_SIZE), 40);
    }
}

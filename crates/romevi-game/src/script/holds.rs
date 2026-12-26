// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's held location categories, read only.
//!
//! A game script can hold a whole category of places (cash machines, shops, ...) with
//! `_SET_HELD_LOCATION_CATEGORY(category, true)`; while any script holds it, the category is held.
//! The game keeps two lists:
//!
//! - **the holders**: one `{u32 thread id, u32 category, u32}` entry (12 bytes) per hold, the
//!   thread id being the holding thread's own (`script::field::ID`). A release removes only the
//!   calling thread's entry, so a category stays held while another thread still holds it;
//! - **the held categories**: the plain list `_GET_HELD_LOCATION_CATEGORY` reads, a `u32` each.
//!
//! "Held" is one of two readings: a listed category may instead be the category's world system
//! switched on while it is listed. The lists read the same either way; which one the game means
//! is decided in the game and kept by the framework's places (`LISTED_MEANS`), not here.
//!
//! Nothing here writes either list: a hold is released with the native, in the holder's own
//! scope. A list that does not read as expected (a count above its capacity, a capacity out of
//! reason, a pointer that cannot be read) is not this build's and gives nothing.

use crate::image::Image;

/// The held categories: their count, and the pointer to them (`u32` each).
const HELD_COUNT: u64 = 0x9E2_539C;
const HELD: u64 = 0x9E2_53A0;
/// The holders: capacity, count and the pointer to their entries.
const HOLDERS_CAPACITY: u64 = 0x92D_FAE8;
const HOLDERS_COUNT: u64 = 0x92D_FAEC;
const HOLDERS: u64 = 0x92D_FAF0;
/// Bytes per holder entry.
pub const ENTRY: usize = 12;
/// More entries than this is not the list.
pub const MAX_ENTRIES: u32 = 4096;
/// Where in a holder entry its category is (u32; the thread's id is first).
const ENTRY_CATEGORY: usize = 4;

/// One hold: which thread holds which category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Holder {
    /// The holding script thread's id.
    pub thread: u32,
    /// The category's hash.
    pub category: u32,
}

/// Whether a list's capacity and count read as the list: the count within the capacity, the
/// capacity within reason.
pub fn plausible(capacity: u32, count: u32) -> bool {
    capacity <= MAX_ENTRIES && count <= capacity
}

/// The holder entries in `block`, `count` of them; `None` when the block is too short.
pub fn parse_holders(count: u32, block: &[u8]) -> Option<Vec<Holder>> {
    let length = (count as usize).checked_mul(ENTRY)?;
    let block = block.get(..length)?;
    Some(
        block
            .as_chunks::<ENTRY>()
            .0
            .iter()
            .map(|entry| {
                let word =
                    |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().expect("4 bytes"));
                Holder {
                    thread: word(0),
                    category: word(ENTRY_CATEGORY),
                }
            })
            .collect(),
    )
}

/// The categories in `block`, `count` of them; `None` when the block is too short.
pub fn parse_held(count: u32, block: &[u8]) -> Option<Vec<u32>> {
    let length = (count as usize).checked_mul(4)?;
    let block = block.get(..length)?;
    Some(
        block
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| u32::from_le_bytes(*word))
            .collect(),
    )
}

/// A list's entries at `pointer`, `length` bytes; none when they cannot be read.
fn entries(image: &Image, pointer: u64, length: usize) -> Option<Vec<u8>> {
    if length == 0 {
        return Some(Vec::new());
    }
    if pointer < crate::image::LOWEST_ADDRESS {
        return None;
    }
    let mut block = vec![0u8; length];
    image.read_into(pointer, &mut block).then_some(block)
}

/// The categories held now; `None` when the list does not read as this build's.
pub fn held(image: &Image) -> Option<Vec<u32>> {
    let count = image.read_u32(image.at(HELD_COUNT))?;
    let pointer = image.read_u64(image.at(HELD))?;
    if count > MAX_ENTRIES {
        return None;
    }
    let block = entries(image, pointer, count as usize * 4)?;
    parse_held(count, &block)
}

/// Every hold now, by thread; `None` when the list does not read as this build's.
pub fn holders(image: &Image) -> Option<Vec<Holder>> {
    let capacity = image.read_u32(image.at(HOLDERS_CAPACITY))?;
    let count = image.read_u32(image.at(HOLDERS_COUNT))?;
    let pointer = image.read_u64(image.at(HOLDERS))?;
    if !plausible(capacity, count) {
        return None;
    }
    let block = entries(image, pointer, count as usize * ENTRY)?;
    parse_holders(count, &block)
}

/// What the lists hold where, for the log when they cannot be read.
pub fn report(image: &Image) -> String {
    format!(
        "held: count at +{HELD_COUNT:#x} {:?}, list at +{HELD:#x} {:#x?}; holders: capacity at \
         +{HOLDERS_CAPACITY:#x} {:?}, count at +{HOLDERS_COUNT:#x} {:?}, list at +{HOLDERS:#x} \
         {:#x?}",
        image.read_u32(image.at(HELD_COUNT)),
        image.read_u64(image.at(HELD)),
        image.read_u32(image.at(HOLDERS_CAPACITY)),
        image.read_u32(image.at(HOLDERS_COUNT)),
        image.read_u64(image.at(HOLDERS)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(thread: u32, category: u32) -> [u8; ENTRY] {
        let mut bytes = [0u8; ENTRY];
        bytes[..4].copy_from_slice(&thread.to_le_bytes());
        bytes[4..8].copy_from_slice(&category.to_le_bytes());
        bytes
    }

    #[test]
    fn a_holder_list_is_read_from_its_entries() {
        let block: Vec<u8> = [entry(42, 0x1C7A_8485), entry(7, 0x3BCF_3E4C)].concat();
        assert_eq!(
            parse_holders(2, &block),
            Some(vec![
                Holder {
                    thread: 42,
                    category: 0x1C7A_8485
                },
                Holder {
                    thread: 7,
                    category: 0x3BCF_3E4C
                },
            ])
        );
        // Fewer counted than there are: only those.
        assert_eq!(parse_holders(1, &block).unwrap().len(), 1);
        assert_eq!(parse_holders(0, &[]), Some(Vec::new()));
        // More counted than the block has: nothing.
        assert_eq!(parse_holders(3, &block), None);
        assert_eq!(parse_holders(u32::MAX, &block), None);
    }

    #[test]
    fn the_counts_must_read_as_the_list() {
        assert!(plausible(16, 0) && plausible(16, 16) && plausible(MAX_ENTRIES, 3));
        assert!(!plausible(16, 17));
        assert!(!plausible(MAX_ENTRIES + 1, 1));
        assert!(!plausible(u32::MAX, 2));
    }

    #[test]
    fn the_held_list_is_read_as_words() {
        let block: Vec<u8> = [0x1C7A_8485u32, 0x8A6A_62BF]
            .iter()
            .flat_map(|word| word.to_le_bytes())
            .collect();
        assert_eq!(parse_held(2, &block), Some(vec![0x1C7A_8485, 0x8A6A_62BF]));
        assert_eq!(parse_held(3, &block), None);
        assert_eq!(parse_held(0, &[]), Some(Vec::new()));
    }

    #[test]
    fn the_offsets_are_inside_the_image() {
        for offset in [HELD_COUNT, HELD, HOLDERS_CAPACITY, HOLDERS_COUNT, HOLDERS] {
            assert!(offset > 0x1000 && offset + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
        // The holders' capacity, count and pointer sit side by side, the pointer aligned.
        assert_eq!(HOLDERS_COUNT, HOLDERS_CAPACITY + 4);
        assert_eq!(HOLDERS, HOLDERS_COUNT + 4);
        assert_eq!(HELD, HELD_COUNT + 4);
        assert_eq!(HOLDERS % 8, 0);
        assert_eq!(HELD % 8, 0);
    }
}

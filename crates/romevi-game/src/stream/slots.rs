// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How full the archetype store is: its slot count and the bitmap of the slots in use.
//!
//! Every archetype file registered takes one slot of the store, most of them the game's own,
//! and the game stops when a registration finds none free. The store's count
//! ([`STORE_SLOT_COUNT`]) and its bitmap ([`STORE_USED_BITMAP`]) are read before each new
//! archetype file; a count that is not plausible, or a bitmap that cannot be read, is not used:
//! the file is registered as before, and the log says once that the store was not counted.

use std::sync::atomic::{AtomicBool, Ordering};

use super::code::{STORE_SLOT_COUNT, STORE_USED_BITMAP};
use crate::image::{Image, LOWEST_ADDRESS};

/// The most slots a store can have: one more than the mask of a local slot (22 bits).
pub const MOST_SLOTS: u32 = 1 << 22;
/// Bits in a byte of the bitmap.
const BITS: u32 = u8::BITS;

/// Whether the count was said in the log, and whether that it could not be read was.
static SAID: AtomicBool = AtomicBool::new(false);
static SAID_UNREADABLE: AtomicBool = AtomicBool::new(false);

/// How many of the first `count` slots `bitmap` marks in use (slot `n` is bit `n % 8` of byte
/// `n / 8`).
pub fn used(bitmap: &[u8], count: u32) -> u32 {
    (0..count)
        .filter(|slot| {
            let byte = (slot / BITS) as usize;
            bitmap
                .get(byte)
                .is_some_and(|bits| bits & (1 << (slot % BITS)) != 0)
        })
        .count() as u32
}

/// Whether `count` can be a store's slot count.
pub fn plausible(count: u32) -> bool {
    (1..=MOST_SLOTS).contains(&count)
}

/// The store at `store`'s slots in use and its slot count; none when they can't be read.
pub fn read(image: &Image, store: u64) -> Option<(u32, u32)> {
    let count = image
        .read_u32(store + STORE_SLOT_COUNT)
        .filter(|count| plausible(*count))?;
    let bitmap = image
        .read_u64(store + STORE_USED_BITMAP)
        .filter(|at| *at >= LOWEST_ADDRESS)?;
    let mut bits = vec![0; count.div_ceil(BITS) as usize];
    image
        .read_into(bitmap, &mut bits)
        .then(|| (used(&bits, count), count))
}

/// The free slots of the archetype store at `store`; `u32::MAX` (not counted) when it can't be
/// read. The first count and the first failure are logged once a run.
pub fn free(image: &Image, store: u64) -> u32 {
    let Some((used, count)) = read(image, store) else {
        if !SAID_UNREADABLE.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "archetype files: the game's archetype store could not be counted; files are \
                 registered without a count"
            );
        }
        return u32::MAX;
    };
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!("archetype files: {used} of {count} slots used");
    }
    count - used
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_used_bits_of_the_count_are_counted() {
        assert_eq!(used(&[0b1000_0101, 0xFF], 8), 3);
        assert_eq!(used(&[0xFF, 0b0000_0011], 10), 10);
        assert_eq!(
            used(&[0xFF, 0xFF], 9),
            9,
            "bits past the count are left out"
        );
        assert_eq!(used(&[0xFF], 12), 8, "a short bitmap counts what it has");
    }

    #[test]
    fn a_count_is_plausible_only_between_one_and_the_most_slots() {
        assert!(!plausible(0));
        assert!(plausible(1));
        assert!(plausible(7_500));
        assert!(plausible(MOST_SLOTS));
        assert!(!plausible(MOST_SLOTS + 1));
    }
}

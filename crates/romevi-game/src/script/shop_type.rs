// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which kind of place the game's shop service is started for.
//!
//! Every shop, bank and gas station of the game is run by one script ([`SHOP_SERVICE`]), a thread
//! a place, all started at one entry. Which kind of place it is stands only in the start's boxed
//! argument, a script object that leads to a short list of boxed values; the script picks what
//! to do by one of them, the kind ([`KINDS`], the values its own switch knows).
//!
//! [`of`] looks for that value with guarded reads only: from the argument through the pointers
//! of each object, nearest first, up to [`DEEPEST`] steps and [`MOST_OBJECTS`] objects. A boxed
//! value is an object's class and the value after it. The kind is told only when the nearest
//! objects with a kind all name the same one; anything else is no answer. The layout was read in
//! the script's code; the walk has not been seen against a real start yet.

use std::collections::{BTreeSet, VecDeque};

use crate::image::HEAP;

/// The game's script for shops, banks, gas stations and the like (`worldshops`).
pub const SHOP_SERVICE: u32 = 0x9866_AF61;
/// The kind of a gas station (`gasstation`).
pub const GAS_STATION: u32 = 0x6A0B_F12F;
/// The kinds of place the service's own switch knows, in order.
pub const KINDS: [u32; 32] = [
    0x0474_30EA,
    0x0491_77FE,
    0x0A1D_2E2D,
    0x100E_4E59,
    0x19B3_9FBD,
    0x2791_E101,
    0x2D62_8655,
    0x359A_0E32,
    0x3A15_DB98,
    0x3DA6_786C,
    0x3F50_F40F,
    0x43D7_60CB,
    0x48B9_FA8E,
    0x5102_9D88,
    0x5869_864A,
    0x5A5D_0EAC,
    0x5C8B_C9A8,
    0x5FEF_989B,
    GAS_STATION,
    0x6DDC_7642,
    0x78F7_95D4,
    0xC228_6F01,
    0xC3AF_76D6,
    0xCE2C_423E,
    0xCEAD_8F2A,
    0xD5A2_5A28,
    0xD85C_6E4D,
    0xDD94_C23E,
    0xE69E_FB52,
    0xF2D1_89B2,
    0xFCC7_049B,
    0xFF99_2F08,
];

/// How far from the argument, in pointers followed, and how many objects are looked at.
pub const DEEPEST: usize = 8;
pub const MOST_OBJECTS: usize = 384;
/// How much of an object is looked at: its class and the fields after it.
pub const OBJECT_BYTES: usize = 0x40;
const WORD: usize = 8;

/// What the walk found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// The kind, and how many pointers away it was.
    Kind { kind: u32, depth: usize },
    /// Two different kinds equally near.
    Several { depth: usize },
    /// None within the limits, after this many objects.
    Nothing { objects: usize },
}

impl Found {
    /// The kind, when there is one answer.
    pub fn kind(self) -> Option<u32> {
        match self {
            Self::Kind { kind, .. } => Some(kind),
            Self::Several { .. } | Self::Nothing { .. } => None,
        }
    }
}

/// The kind the start argument at `argument` leads to, read through `read` (an object's first
/// bytes; `None` when they cannot be read). `image` is where the game's own code and data are:
/// nothing there is followed.
pub fn of(
    argument: u64,
    image: &std::ops::Range<u64>,
    read: impl Fn(u64) -> Option<[u8; OBJECT_BYTES]>,
) -> Found {
    let mut seen = BTreeSet::from([argument]);
    let mut queue = VecDeque::from([(argument, 0)]);
    let mut kinds: BTreeSet<u32> = BTreeSet::new();
    let mut found_at = None;
    let mut objects = 0;
    while let Some((address, depth)) = queue.pop_front() {
        // The queue goes outward: past the depth of the first kind there is nothing to add.
        if found_at.is_some_and(|at| depth > at) {
            break;
        }
        let Some(bytes) = read(address) else {
            continue;
        };
        objects += 1;
        if let Some(kind) = boxed_kind(&bytes) {
            kinds.insert(kind);
            found_at = Some(depth);
        }
        if depth == DEEPEST {
            continue;
        }
        for word in bytes.as_chunks::<WORD>().0 {
            let next = u64::from_le_bytes(*word);
            let object =
                HEAP.contains(&next) && next.is_multiple_of(WORD as u64) && !image.contains(&next);
            if object && seen.len() < MOST_OBJECTS && seen.insert(next) {
                queue.push_back((next, depth + 1));
            }
        }
    }
    let mut kinds = kinds.into_iter();
    match (found_at, kinds.next(), kinds.next()) {
        (Some(depth), Some(kind), None) => Found::Kind { kind, depth },
        (Some(depth), Some(_), Some(_)) => Found::Several { depth },
        _ => Found::Nothing { objects },
    }
}

/// The kind a boxed value holds: an object whose class is followed by one of [`KINDS`].
fn boxed_kind(bytes: &[u8; OBJECT_BYTES]) -> Option<u32> {
    let class = u64::from_le_bytes(bytes[..WORD].try_into().expect("eight bytes"));
    let value = u32::from_le_bytes(bytes[WORD..WORD + 4].try_into().expect("four bytes"));
    (HEAP.contains(&class) && KINDS.binary_search(&value).is_ok()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const IMAGE: std::ops::Range<u64> = 0x1_4000_0000..0x1_5000_0000;
    const CLASS: u64 = 0x1_4600_0000;
    const ARGUMENT: u64 = 0x2_0000_0000;
    const BANK: u32 = 0x3A15_DB98;

    /// Objects by address, each a list of words.
    #[derive(Default)]
    struct Memory(BTreeMap<u64, Vec<u64>>);

    impl Memory {
        fn with(mut self, address: u64, words: &[u64]) -> Self {
            self.0.insert(address, words.to_vec());
            self
        }

        fn of(&self) -> Found {
            of(ARGUMENT, &IMAGE, |address| {
                let words = self.0.get(&address)?;
                let mut bytes = [0; OBJECT_BYTES];
                for (place, word) in bytes.chunks_exact_mut(WORD).zip(words) {
                    place.copy_from_slice(&word.to_le_bytes());
                }
                Some(bytes)
            })
        }
    }

    const LIST: u64 = 0x2_0000_1000;
    const NUMBER: u64 = 0x2_0000_2000;
    const KIND: u64 = 0x2_0000_3000;
    const OTHER: u64 = 0x2_0000_4000;

    #[test]
    fn the_kinds_are_in_order() {
        assert!(KINDS.is_sorted_by(|one, next| one < next));
        assert!(KINDS.binary_search(&GAS_STATION).is_ok());
    }

    #[test]
    fn the_kind_is_found_through_the_argument_s_objects() {
        let memory = Memory::default()
            .with(ARGUMENT, &[CLASS, LIST])
            .with(LIST, &[CLASS, NUMBER, KIND])
            .with(NUMBER, &[CLASS, 12])
            .with(KIND, &[CLASS, u64::from(GAS_STATION)]);
        let found = memory.of();
        assert_eq!(
            found,
            Found::Kind {
                kind: GAS_STATION,
                depth: 2
            }
        );
        assert_eq!(found.kind(), Some(GAS_STATION));
    }

    #[test]
    fn two_kinds_equally_near_are_no_answer_and_a_farther_one_does_not_count() {
        let both = Memory::default()
            .with(ARGUMENT, &[CLASS, KIND, OTHER])
            .with(KIND, &[CLASS, u64::from(GAS_STATION)])
            .with(OTHER, &[CLASS, u64::from(BANK)]);
        assert_eq!(both.of(), Found::Several { depth: 1 });
        assert_eq!(both.of().kind(), None);
        let farther = Memory::default()
            .with(ARGUMENT, &[CLASS, KIND, LIST])
            .with(KIND, &[CLASS, u64::from(BANK)])
            .with(LIST, &[CLASS, OTHER])
            .with(OTHER, &[CLASS, u64::from(GAS_STATION)]);
        assert_eq!(farther.of().kind(), Some(BANK), "the nearest one");
    }

    #[test]
    fn a_ring_a_wild_pointer_and_the_game_s_own_data_end_the_walk() {
        let ring = Memory::default()
            .with(ARGUMENT, &[CLASS, LIST, 0x33, CLASS + 8])
            .with(LIST, &[CLASS, ARGUMENT, OTHER])
            .with(CLASS + 8, &[CLASS, u64::from(GAS_STATION)]);
        assert_eq!(ring.of(), Found::Nothing { objects: 2 });
        assert_eq!(Memory::default().of(), Found::Nothing { objects: 0 });
        // The value alone, without a class before it, is no boxed value.
        let bare = Memory::default().with(ARGUMENT, &[7, u64::from(GAS_STATION)]);
        assert_eq!(bare.of().kind(), None);
    }

    #[test]
    fn the_walk_is_bounded() {
        // Each object leads to the next, farther than the walk goes.
        let mut memory = Memory::default();
        let at = |step: u64| ARGUMENT + step * 0x100;
        for step in 0..DEEPEST as u64 + 4 {
            memory = memory.with(at(step), &[CLASS, at(step + 1)]);
        }
        assert_eq!(
            memory.of(),
            Found::Nothing {
                objects: DEEPEST + 1
            }
        );
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's pending-creation sets, read without calling the game: how many objects, peds and
//! vehicles it is still creating, and how many each set has room for.
//!
//! What this build shows (offsets from the image base, read with a disassembler; the dump of a
//! session agreed): a manager pointer at [`MANAGER`], and in the manager three sets of
//! `{u32 capacity, u32 count, u32 ids[100]}`: objects at `+0x2F60`, peds at `+0x30F8`, vehicles
//! at `+0x3290` (their callers of the insert `+0x20A34A0`, at `+0x3F309B9`, `+0x3F30AD9` and
//! `+0xF3E0A9`, add those offsets). Each set has a lock of its own beside it, which this does not
//! take: a reading may be a frame old, never torn into a wrong kind. The insert does not check the
//! capacity (`guards/creation.rs` does now).

use crate::hooks::decode::Memory;
use crate::image::Image;

/// The pointer to the creation manager.
pub const MANAGER: u64 = 0x99A_AD30;

/// Where each set is in the manager: objects, peds, vehicles.
pub const OBJECTS: u64 = 0x2F60;
pub const PEDS: u64 = 0x30F8;
pub const VEHICLES: u64 = 0x3290;

/// A set's fields: its capacity, then its count.
const CAPACITY: u64 = 0;
const COUNT: u64 = 4;
/// The capacity every set has in this build; a reading with another is refused.
pub const SET_CAPACITY: u32 = 100;

/// What a set holds the ids of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Objects,
    Peds,
    Vehicles,
}

impl Kind {
    /// The kinds, in the order [`pending`] answers them.
    pub const ALL: [Kind; 3] = [Kind::Objects, Kind::Peds, Kind::Vehicles];

    /// Where its set is in the manager.
    fn offset(self) -> u64 {
        match self {
            Kind::Objects => OBJECTS,
            Kind::Peds => PEDS,
            Kind::Vehicles => VEHICLES,
        }
    }

    /// Its name in the log, plural.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Objects => "objects",
            Kind::Peds => "peds",
            Kind::Vehicles => "vehicles",
        }
    }
}

/// One set: how many wait to be created, and its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pending {
    pub kind: Kind,
    pub count: u32,
    pub capacity: u32,
}

/// How many of `kind` wait to be created, in a reading of [`pending`].
pub fn waiting(sets: &[Pending; 3], kind: Kind) -> Option<u32> {
    sets.iter()
        .find(|set| set.kind == kind)
        .map(|set| set.count)
}

/// The three sets of the game, objects, peds and vehicles; `None` when the manager is not there
/// yet or a set does not add up.
pub fn pending(image: &Image) -> Option<[Pending; 3]> {
    read(image, image.base)
}

/// The three sets, for the title at `base` in `memory`.
pub fn read(memory: &impl Memory, base: u64) -> Option<[Pending; 3]> {
    let manager = memory.u64(base + MANAGER)?;
    if !crate::image::plausible(manager) {
        return None;
    }
    let set = |kind: Kind| -> Option<Pending> {
        let at = manager + kind.offset();
        let capacity = memory.u32(at + CAPACITY)?;
        let count = memory.u32(at + COUNT)?;
        (capacity == SET_CAPACITY).then_some(Pending {
            kind,
            count,
            capacity,
        })
    };
    Some([set(Kind::Objects)?, set(Kind::Peds)?, set(Kind::Vehicles)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A title at [`BASE`] with its manager pointer, and a manager at [`AT`].
    struct Fake {
        manager: u64,
        sets: Vec<(u64, [u32; 2])>,
    }

    const BASE: u64 = 0x1_4000_0000;
    const AT: u64 = 0x2_0000_0000;

    impl Memory for Fake {
        fn read_into(&self, address: u64, out: &mut [u8]) -> bool {
            let bytes: Vec<u8> = if address == BASE + MANAGER {
                self.manager.to_le_bytes().to_vec()
            } else if let Some((_, fields)) =
                self.sets.iter().find(|(offset, _)| AT + offset == address)
            {
                fields
                    .iter()
                    .flat_map(|field| field.to_le_bytes())
                    .collect()
            } else if let Some((_, fields)) = self
                .sets
                .iter()
                .find(|(offset, _)| AT + offset + COUNT == address)
            {
                fields[1].to_le_bytes().to_vec()
            } else {
                return false;
            };
            let length = out.len().min(bytes.len());
            out[..length].copy_from_slice(&bytes[..length]);
            length == out.len()
        }
    }

    fn sets(vehicles: u32) -> Vec<(u64, [u32; 2])> {
        vec![
            (OBJECTS, [SET_CAPACITY, 1]),
            (PEDS, [SET_CAPACITY, 2]),
            (VEHICLES, [SET_CAPACITY, vehicles]),
        ]
    }

    #[test]
    fn the_three_sets_are_read_in_their_order() {
        let fake = Fake {
            manager: AT,
            sets: sets(60),
        };
        let read = read(&fake, BASE).unwrap();
        assert_eq!(
            read.map(|set| (set.kind, set.count)),
            [(Kind::Objects, 1), (Kind::Peds, 2), (Kind::Vehicles, 60)]
        );
        assert!(read.iter().all(|set| set.capacity == SET_CAPACITY));
    }

    #[test]
    fn a_missing_manager_or_a_set_that_does_not_add_up_reads_nothing() {
        let none = Fake {
            manager: 0,
            sets: sets(1),
        };
        assert_eq!(read(&none, BASE), None);
        let mut odd = sets(1);
        odd[2].1[0] = 7;
        let odd = Fake {
            manager: AT,
            sets: odd,
        };
        assert_eq!(read(&odd, BASE), None, "another capacity: another build");
    }
}

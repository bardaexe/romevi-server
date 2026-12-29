// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Everything fitted on a vehicle, read in the game's memory. A native gives one
//! slot's part, which would take a call for each of 871 slots.
//!
//! What this build shows (game build 1.0.2.1; offsets from the image base, read with a disassembler and
//! in a dump of the running game's 822 vehicles, nothing run):
//!
//! - A vehicle's look component (the plate's: [`super::number_plate`]) counts its parts at [`COUNT`] and
//!   points at an array of as many records at [`RECORDS`]. `_GET_CURRENT_MOD_ITEM_IN_SLOT_ON_VEHICLE`
//!   (`+0x1244DC0`) walks it: a record names its part at [`PART`], and its definition at [`DEFINITION`]
//!   the slot, at [`SLOT`].
//! - Paint, finish, livery, wheels, interior, tints and lights are parts like any other. A car of the
//!   streets has 33 to 165.
//! - Fitting and removing are queued (`+0x3D1E560`): [`TO_ADD`] and [`TO_REMOVE`] point at what waits,
//!   counted at [`WAITING`].
//!
//! Nothing of the game's is called: the byte runs in [`CODES`] vouch for the layout, and another build
//! leaves the feature off ([`supported`]).

use crate::hooks::decode::Memory;
use crate::image::Image;
use crate::pools;
use crate::ui::code::{self, Code};

use super::number_plate::{LOOKUP, LOOKUP_COLUMN};

/// How many parts are fitted, in the look component.
const COUNT: u64 = 0x304;
/// The array of pointers to the fitted parts' records, in the look component.
const RECORDS: u64 = 0x308;
/// The parts waiting to be fitted and to be taken off, in the look component; 0 for none.
const TO_ADD: u64 = 0x288;
const TO_REMOVE: u64 = 0x290;
/// How many wait, in either.
const WAITING: u64 = 0xC;
/// A record's part, and the part's definition.
const PART: u64 = 0x20;
const DEFINITION: u64 = 0x10;
/// The slot a part takes, in its definition.
const SLOT: u64 = 0xC;
/// More parts than any vehicle has: a count past it is not one.
const MOST: usize = 512;
/// The bytes of a pointer.
const POINTER: usize = 8;

/// The fitted parts counted, and their records' array (`+0x1244DE3`, `+0x1244DEF`).
const LIST: Code = Code {
    name: "parts: the fitted list",
    rva: 0x124_4DE3,
    bytes: "44 8B B0 04 03 00 00 4D 85 F6 74 3D 4C 8B B8 08 03 00 00 49 C1 E6 03",
};
/// A record's definition, and the definition's slot (`+0x1244E02`).
const RECORD_SLOT: Code = Code {
    name: "parts: a part's slot",
    rva: 0x124_4E02,
    bytes: "4F 8B 2C 27 48 89 DA 49 8B 45 10 8B 48 0C",
};
/// A record's part (`+0x1244E28`).
const RECORD_PART: Code = Code {
    name: "parts: a record's part",
    rva: 0x124_4E28,
    bytes: "41 8B 4D 20 89 0E",
};
/// What waits to be fitted, and its count (`+0x3D1E5E0`).
const ADDITIONS: Code = Code {
    name: "parts: the parts to fit",
    rva: 0x3D1_E5E0,
    bytes: "48 8B 86 88 02 00 00 48 85 C0 74 34 8B 48 0C",
};
/// What waits to be taken off, and its count (`+0x3D1E599`).
const REMOVALS: Code = Code {
    name: "parts: the parts to take off",
    rva: 0x3D1_E599,
    bytes: "48 8B 86 90 02 00 00 48 85 C0 0F 84 EC 03 00 00 8B 48 0C",
};

/// Every byte run this module's layout rests on.
const CODES: [&Code; 7] = [
    &LOOKUP,
    &LOOKUP_COLUMN,
    &LIST,
    &RECORD_SLOT,
    &RECORD_PART,
    &ADDITIONS,
    &REMOVALS,
];

/// Whether this game has the layout as read: every byte run of [`CODES`] holds (each is checked and
/// logged). The caller checks once and leaves the feature off when it does not.
pub fn supported(image: &Image) -> bool {
    code::all_hold(image, &CODES)
}

/// The fitted parts' records of one vehicle: another array means that something was fitted or taken
/// off since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records {
    /// Whether parts still wait to be fitted or taken off.
    pub waiting: bool,
    records: Vec<u64>,
}

/// One part on a vehicle, and the slot it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fitted {
    pub slot: u32,
    pub part: u32,
}

/// The records of the vehicle whose pool handle is `handle`; none when it has no look component or no
/// parts yet, as one still being made.
pub fn records(memory: &impl Memory, table: u64, handle: u32) -> Option<Records> {
    let component = pools::component(memory, table, handle, pools::component::LOOK_COLUMN)?;
    let count = usize::try_from(memory.u32(component + COUNT)?).ok()?;
    if !(1..=MOST).contains(&count) {
        return None;
    }
    let mut bytes = vec![0; count * POINTER];
    if !memory.read_into(memory.u64(component + RECORDS)?, &mut bytes) {
        return None;
    }
    let (pointers, _) = bytes.as_chunks::<POINTER>();
    let waits = |queue: u64| match memory.u64(component + queue) {
        Some(0) | None => false,
        Some(queue) => memory.u32(queue + WAITING).is_some_and(|count| count != 0),
    };
    Some(Records {
        waiting: waits(TO_ADD) || waits(TO_REMOVE),
        records: pointers.iter().map(|at| u64::from_le_bytes(*at)).collect(),
    })
}

/// The parts `records` name; none when one does not read, as when the game let it go meanwhile.
pub fn parts(memory: &impl Memory, records: &Records) -> Option<Vec<Fitted>> {
    let part = |record: &u64| {
        let definition = memory.u64(record.checked_add(DEFINITION)?)?;
        Some(Fitted {
            slot: memory.u32(definition.checked_add(SLOT)?)?,
            part: memory.u32(record.checked_add(PART)?)?,
        })
    };
    records.records.iter().map(part).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;
    use crate::pools::tests::{COMPONENTS, world};
    use crate::pools::{VEHICLE, handle};

    /// Where the tests' look component, its list, its records and their definitions are.
    const LOOK_STORE: u64 = 0x63_0000;
    const LIST_AT: u64 = 0x64_0000;
    const RECORDS_AT: u64 = 0x65_0000;
    const DEFINITIONS_AT: u64 = 0x66_0000;
    const QUEUE_AT: u64 = 0x67_0000;
    /// Room for each of them.
    const ROOM: usize = 0x600;
    const APART: u64 = 0x40;
    /// The look column of the tests' vehicles (the seats are column 1), of three.
    const LOOK: u8 = 2;
    const COLUMNS: u64 = 3;
    /// The seat indices and stores of `pools::tests::world`.
    const INDICES: u64 = 0x61_0000;
    const STORES: u64 = 0x62_0000;
    const TYPE_BLOCK: u64 = 0x238;
    /// The car in slot 1 (generation 5).
    const CAR_SLOT: u32 = 1;

    /// The pools' world, with `fitted` (slot, part) on the car in slot 1.
    fn car_with(fitted: &[(u32, u32)]) -> (Blocks, u32) {
        let mut m = world();
        let block = COMPONENTS + u64::from(VEHICLE) * TYPE_BLOCK;
        m.put(block + pools::component::LOOK_COLUMN, &[LOOK]);
        let cell = u64::from(CAR_SLOT) * COLUMNS + u64::from(LOOK);
        m.put(INDICES + cell * 2, &0u16.to_le_bytes());
        m.put(STORES + u64::from(LOOK) * 16, &LOOK_STORE.to_le_bytes());
        for at in [LOOK_STORE, LIST_AT, RECORDS_AT, DEFINITIONS_AT, QUEUE_AT] {
            m.block(at, ROOM);
        }
        m.put(LOOK_STORE + COUNT, &(fitted.len() as u32).to_le_bytes());
        m.put(LOOK_STORE + RECORDS, &LIST_AT.to_le_bytes());
        for (index, (slot, part)) in (0u64..).zip(fitted) {
            let record = RECORDS_AT + index * APART;
            let definition = DEFINITIONS_AT + index * APART;
            m.put(LIST_AT + index * 8, &record.to_le_bytes());
            m.put(record + DEFINITION, &definition.to_le_bytes());
            m.put(record + PART, &part.to_le_bytes());
            m.put(definition + SLOT, &slot.to_le_bytes());
        }
        (m, handle(VEHICLE, CAR_SLOT, 0xC000_0000 | 5 << 17))
    }

    #[test]
    fn the_parts_are_read_with_their_slots() {
        let (m, car) = car_with(&[(7, 70), (8, 80)]);
        let records = records(&m, COMPONENTS, car).unwrap();
        assert!(!records.waiting);
        let fitted = parts(&m, &records).unwrap();
        assert_eq!(fitted[0], Fitted { slot: 7, part: 70 });
        assert_eq!(fitted[1], Fitted { slot: 8, part: 80 });
    }

    #[test]
    fn what_waits_is_said_and_an_empty_queue_is_nothing() {
        for queue in [TO_ADD, TO_REMOVE] {
            let (mut m, car) = car_with(&[(7, 70)]);
            m.put(LOOK_STORE + queue, &QUEUE_AT.to_le_bytes());
            assert!(!records(&m, COMPONENTS, car).unwrap().waiting);
            m.put(QUEUE_AT + WAITING, &1u32.to_le_bytes());
            assert!(records(&m, COMPONENTS, car).unwrap().waiting);
        }
    }

    #[test]
    fn a_vehicle_still_being_made_or_a_list_that_does_not_read_has_none() {
        let (m, car) = car_with(&[]);
        assert_eq!(records(&m, COMPONENTS, car), None);
        let (mut m, car) = car_with(&[(7, 70)]);
        m.put(LIST_AT, &1u64.to_le_bytes());
        let broken = records(&m, COMPONENTS, car).unwrap();
        assert_eq!(parts(&m, &broken), None);
        m.put(LOOK_STORE + COUNT, &u32::MAX.to_le_bytes());
        assert_eq!(records(&m, COMPONENTS, car), None);
    }

    #[test]
    fn the_layout_s_byte_runs_are_well_formed() {
        for code in CODES {
            assert!(!code::runs(code.bytes).is_empty(), "{}", code.name);
        }
    }
}

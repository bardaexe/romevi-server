// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/native_settings.rs` (a button row made from the brightness
// button's constructor and a changed copy of its virtual table, a plain row, a switch and a gauge
// made from a copy of the game's own reference with the place of our value, sections by their
// heading). Changed by the ROME VI contributors, 2026: the pool is asked for room before every
// row, rows and sections are given their order, and a row can be greyed.

//! Rows and sections of ours in a tab of the Settings screen, made by the game's own functions
//! while the game fills that tab.
//!
//! The rows of a tab come from one pool of the game, 80 in this build, and go back to it when a
//! tab is built again (read: the build starts by freeing the rows before). An empty pool ends the
//! game, so [`Pool::room`] is asked before each row.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::code::{
    ADD_ROW, BUTTON_CLASS, BUTTON_ROW, FIND_SECTION, GROW_SECTION, MAKE_ROW, MODEL_SECTION_ARRAY,
    MODEL_SECTIONS, NO_COMMAND, READ_STATE, READ_VALUES, ROW_GREYED, ROW_HELP, ROW_LABEL,
    ROW_ORDER, ROW_POOL, ROW_STATE, SECTION_BYTES, SECTION_ROOM, SECTION_ROW_ARRAY, SECTION_ROWS,
    SHOW_STATE, SLOT,
};
use super::memory::Memory;
use super::references::Reference;
use crate::image::Image;

/// The pool's header: the bytes of a row, how many rows there are, how many are used, and the
/// first free one (its low half; [`NO_ROW`] when there is none).
const POOL_ROW_BYTES: u64 = 0x08;
const POOL_CAPACITY: u64 = 0x0C;
const POOL_USED: u64 = 0x10;
const POOL_FREE: u64 = 0x20;
const NO_ROW: u32 = 0x1_FFFE;
/// The bytes of a row in this build. Another number is another pool.
const ROW_BYTES: u32 = 0x90;
/// The most rows a pool is believed to have.
const MOST_ROWS: u32 = 4096;
/// Rows always left to the game.
const KEPT_FREE: u32 = 4;
/// The most sections of a tab, and rows of a section, that are read.
const MOST_SECTIONS: u32 = 64;
const MOST_SECTION_ROWS: u32 = 512;
/// The bytes of a pointer in a section's rows.
const POINTER: u64 = 8;

/// The rows' pool, as it is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pool {
    pub capacity: u32,
    pub used: u32,
    /// The free list is at its end.
    empty: bool,
}

impl Pool {
    /// The pool the pointer at `pointer` leads to, when it has the shape of this build's.
    pub fn read(memory: &impl Memory, pointer: u64) -> Option<Self> {
        let pool = memory.pointer(pointer)?;
        let capacity = memory.u32(pool + POOL_CAPACITY)?;
        let used = memory.u32(pool + POOL_USED)?;
        let shaped = memory.u32(pool + POOL_ROW_BYTES)? == ROW_BYTES
            && (1..=MOST_ROWS).contains(&capacity)
            && used <= capacity;
        shaped.then_some(Self {
            capacity,
            used,
            empty: memory.u32(pool + POOL_FREE)? == NO_ROW,
        })
    }

    /// The pool of the game now.
    pub fn now(image: &Image) -> Option<Self> {
        Self::read(image, image.at(ROW_POOL))
    }

    /// How many rows we may still take.
    pub fn room(&self) -> u32 {
        if self.empty {
            0
        } else {
            (self.capacity - self.used).saturating_sub(KEPT_FREE)
        }
    }
}

/// Hand every row of the tab whose rows are in `model` to `visit`, with its section's number.
/// Allocates nothing. How many sections and rows there are.
pub fn each(memory: &impl Memory, model: u64, visit: &mut impl FnMut(u32, u64)) -> (u32, u32) {
    let sections = memory
        .u32(model + MODEL_SECTIONS)
        .filter(|&sections| sections <= MOST_SECTIONS)
        .unwrap_or(0);
    let Some(array) = memory.pointer(model + MODEL_SECTION_ARRAY) else {
        return (0, 0);
    };
    let mut total = 0;
    for number in 0..sections {
        let section = array + u64::from(number) * SECTION_BYTES;
        let rows = memory
            .u32(section + SECTION_ROWS)
            .filter(|&rows| rows <= MOST_SECTION_ROWS)
            .unwrap_or(0);
        let Some(row_array) = memory.pointer(section + SECTION_ROW_ARRAY) else {
            continue;
        };
        total += rows;
        for index in 0..rows {
            if let Some(row) = memory.pointer(row_array + u64::from(index) * POINTER) {
                visit(number, row);
            }
        }
    }
    (sections, total)
}

/// The functions of a button row's virtual table, and the word before it.
const BUTTON_FUNCTIONS: usize = 10;
const BEFORE_TABLE: usize = 1;
/// The functions we change: which interfaces the row has, whether it can be used, and how that is
/// shown.
const INTERFACES: usize = 1;
const CAN_BE_USED: usize = 8;
const SHOWN: usize = 9;

/// Our copy of the button row's virtual table, with the word before it.
static BUTTON_TABLE: [AtomicUsize; BEFORE_TABLE + BUTTON_FUNCTIONS] =
    [const { AtomicUsize::new(0) }; BEFORE_TABLE + BUTTON_FUNCTIONS];

/// Whether a button row of ours can be used: always. (The game's own asks whether the brightness
/// can be set, and shows a padlock when not.) Whether the row is greyed is left as it was set.
unsafe extern "C" fn can_be_used(row: *mut u8) -> bool {
    if !row.is_null() {
        // SAFETY: the game hands the row whose table names this function.
        unsafe { row.add(ROW_STATE as usize).write(0) };
    }
    true
}

/// Make our copy of the button row's table. Once, after the build was checked and before the
/// first row; false when the game's table cannot be read.
pub(super) fn prepare(image: &Image) -> bool {
    let table = image.at(BUTTON_CLASS) - BEFORE_TABLE as u64 * SLOT;
    for (index, place) in BUTTON_TABLE.iter().enumerate() {
        let Some(function) = image.read_u64(table + index as u64 * SLOT) else {
            return false;
        };
        place.store(function as usize, Ordering::Relaxed);
    }
    let changed = [
        (INTERFACES, image.at(NO_COMMAND.rva) as usize),
        (CAN_BE_USED, can_be_used as *const () as usize),
        (SHOWN, image.at(SHOW_STATE.rva) as usize),
    ];
    for (function, address) in changed {
        BUTTON_TABLE[BEFORE_TABLE + function].store(address, Ordering::Release);
    }
    true
}

/// What a row of ours says, by its texts' hashes, and where it stands.
#[derive(Clone, Copy, Debug)]
pub struct Words {
    pub label: u32,
    pub help: u32,
    /// Its place in its section: the highest first.
    pub order: u32,
}

/// The rows of one tab being filled by the game.
pub struct Fill<'a> {
    image: &'a Image,
    model: u64,
}

impl<'a> Fill<'a> {
    /// # Safety
    /// Only inside the game's own call that counts the rows of `model` ([`super::code::COUNT_ROWS`]),
    /// on its thread; the build was checked and [`prepare`] said yes. The `Fill` does not outlive
    /// that call.
    pub unsafe fn new(image: &'a Image, model: u64) -> Self {
        Self { image, model }
    }

    /// The section with this heading, made when there is none; the highest `order` comes first.
    pub fn section(&self, heading: u32, order: u32) -> Option<u64> {
        /// What the game's function takes: the heading and the order.
        #[repr(C)]
        struct Key {
            heading: u32,
            order: u32,
        }
        let mut key = Key { heading, order };
        // SAFETY: `new`'s promise: the game's function, on its thread, for the tab being filled.
        let section = unsafe {
            let find: unsafe extern "C" fn(u64, *mut Key) -> u64 =
                std::mem::transmute(self.image.at(FIND_SECTION.rva) as usize);
            find(self.model, &mut key)
        };
        (section != 0).then_some(section)
    }

    /// A plain row at the end of `section`: its address, or `None` when the pool has no room.
    fn row(&self, section: u64, words: Words) -> Option<u64> {
        if Pool::now(self.image)?.room() == 0 {
            return None;
        }
        // SAFETY: as in `section`; the pool has a free row.
        unsafe {
            let add: unsafe extern "C" fn(u64, u32, u8) =
                std::mem::transmute(self.image.at(ADD_ROW.rva) as usize);
            add(section, words.label, 0);
        }
        let last = self
            .image
            .read_u32(section + SECTION_ROWS)?
            .checked_sub(1)?;
        let rows = self.image.pointer(section + SECTION_ROW_ARRAY)?;
        self.image.pointer(rows + u64::from(last) * POINTER)
    }

    /// Write a row's order, label and help.
    fn describe(row: u64, words: Words) {
        for (field, value) in [
            (ROW_ORDER, words.order),
            (ROW_LABEL, words.label),
            (ROW_HELP, words.help),
        ] {
            // SAFETY: a row the game just took from its pool for us; the fields are inside it.
            unsafe { ((row + field) as *mut u32).write(value) };
        }
    }

    /// A line of text that cannot be pressed. False when the pool has no room.
    pub fn line(&self, section: u64, words: Words) -> bool {
        let Some(row) = self.row(section, words) else {
            return false;
        };
        Self::describe(row, words);
        true
    }

    /// The game's own switch or gauge, like the row `reference` was taken from but with its value
    /// at `place`. False when the pool has no room, or the game made no such row.
    pub(super) fn setting(
        &self,
        section: u64,
        words: Words,
        reference: &Reference,
        place: u64,
    ) -> bool {
        if Pool::now(self.image).is_none_or(|pool| pool.room() == 0) {
            return false;
        }
        let mut copy = reference.at_place(place);
        // SAFETY: as in `section`; the pool has a free row. The reference is a copy of one the
        // game made, with the place of a value of ours that never moves.
        let row = unsafe {
            let make: unsafe extern "C" fn(*mut u64) -> u64 =
                std::mem::transmute(self.image.at(MAKE_ROW.rva) as usize);
            make(copy.as_mut_ptr())
        };
        if row == 0 {
            return false;
        }
        Self::describe(row, words);
        for function in [READ_VALUES, READ_STATE] {
            self.run(row, function);
        }
        self.append(section, row)
    }

    /// Run a virtual function of a row that takes only the row.
    fn run(&self, row: u64, function: u64) {
        let address = self
            .image
            .pointer(row)
            .and_then(|table| self.image.read_u64(table + function * SLOT));
        if let Some(address) = address {
            // SAFETY: a function of the row's own table, which the game runs on each new row too
            // (+0x239E6A2).
            unsafe {
                let run: unsafe extern "C" fn(u64) = std::mem::transmute(address as usize);
                run(row);
            }
        }
    }

    /// Put a row the game made at the end of `section`, as the game does (+0x239E6B4). A row that
    /// finds no room there goes back to the pool.
    fn append(&self, section: u64, row: u64) -> bool {
        let field = |offset| self.image.read_u32(section + offset);
        let (Some(count), Some(room)) = (field(SECTION_ROWS), field(SECTION_ROOM)) else {
            return self.free(row);
        };
        if count >= room {
            // SAFETY: the game's function, on its thread, for a section of the tab being filled.
            unsafe {
                let grow: unsafe extern "C" fn(u64, u32) =
                    std::mem::transmute(self.image.at(GROW_SECTION.rva) as usize);
                grow(section, count + 1 + count / 2);
            }
        }
        let array = self.image.pointer(section + SECTION_ROW_ARRAY);
        match (array, field(SECTION_ROOM)) {
            (Some(array), Some(room)) if count < room => {
                // SAFETY: a place inside the section's array, which has room for it.
                unsafe {
                    ((array + u64::from(count) * POINTER) as *mut u64).write(row);
                    ((section + SECTION_ROWS) as *mut u32).write(count + 1);
                }
                true
            }
            _ => self.free(row),
        }
    }

    /// Give a row that no section has back to its pool; false, for the caller to answer.
    fn free(&self, row: u64) -> bool {
        let function = self
            .image
            .pointer(row)
            .and_then(|table| self.image.read_u64(table));
        if let Some(function) = function {
            // SAFETY: the row's own first function, run as the game does (+0x22FA64B) for a row
            // that nothing holds.
            unsafe {
                let free: unsafe extern "C" fn(u64, u32) = std::mem::transmute(function as usize);
                free(row, 1);
            }
        }
        false
    }

    /// A button; greyed, it cannot be pressed. False when the pool has no room.
    pub fn button(&self, section: u64, words: Words, greyed: bool) -> bool {
        let Some(row) = self.row(section, words) else {
            return false;
        };
        // SAFETY: as in `describe`: the game makes its own brightness button in such a row too
        // (+0x239D7E7). Our table is a copy of that button's, made before the first row.
        unsafe {
            let make: unsafe extern "C" fn(u64) =
                std::mem::transmute(self.image.at(BUTTON_ROW.rva) as usize);
            make(row);
            (row as *mut usize).write(BUTTON_TABLE[BEFORE_TABLE].as_ptr() as usize);
            ((row + ROW_STATE) as *mut u8).write(0);
            ((row + ROW_GREYED) as *mut u8).write(greyed.into());
        }
        Self::describe(row, words);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    const POINTER_AT: u64 = 0x10_0000;
    const POOL: u64 = 0x20_0000;

    fn pool(capacity: u32, used: u32, free: u32) -> Made {
        let mut memory = Made::default();
        memory.put_u64(POINTER_AT, POOL);
        memory.put_u32(POOL + POOL_ROW_BYTES, ROW_BYTES);
        memory.put_u32(POOL + POOL_CAPACITY, capacity);
        memory.put_u32(POOL + POOL_USED, used);
        memory.put_u32(POOL + POOL_FREE, free);
        memory
    }

    fn room(memory: &Made) -> Option<u32> {
        Pool::read(memory, POINTER_AT).map(|pool| pool.room())
    }

    #[test]
    fn some_rows_are_always_left_to_the_game() {
        assert_eq!(room(&pool(80, 0, 0)), Some(80 - KEPT_FREE));
        assert_eq!(room(&pool(80, 80 - KEPT_FREE - 1, 5)), Some(1));
        assert_eq!(room(&pool(80, 80 - KEPT_FREE, 5)), Some(0));
        assert_eq!(room(&pool(80, 80, NO_ROW)), Some(0));
        assert_eq!(room(&pool(80, 10, NO_ROW)), Some(0), "the list says none");
    }

    #[test]
    fn a_pool_of_another_shape_is_not_used() {
        let mut memory = pool(80, 0, 0);
        memory.put_u32(POOL + POOL_ROW_BYTES, 0x98);
        assert_eq!(room(&memory), None);
        assert_eq!(room(&pool(0, 0, 0)), None);
        assert_eq!(room(&pool(80, 81, 0)), None);
        assert_eq!(room(&pool(MOST_ROWS + 1, 0, 0)), None);
        assert_eq!(room(&Made::default()), None);
    }

    #[test]
    fn every_row_of_every_section_is_visited() {
        const MODEL: u64 = 0x30_0000;
        const SECTIONS: u64 = 0x40_0000;
        let mut memory = Made::default();
        memory.put_u32(MODEL + MODEL_SECTIONS, 2);
        memory.put_u64(MODEL + MODEL_SECTION_ARRAY, SECTIONS);
        for (number, rows) in [(0u64, vec![0x50_0000u64, 0x50_0100]), (1, vec![0x50_0200])] {
            let section = SECTIONS + number * SECTION_BYTES;
            let array = 0x60_0000 + number * 0x1000;
            memory.put_u32(section + SECTION_ROWS, rows.len() as u32);
            memory.put_u64(section + SECTION_ROW_ARRAY, array);
            for (index, row) in rows.iter().enumerate() {
                memory.put_u64(array + index as u64 * POINTER, *row);
            }
        }
        let mut seen = Vec::new();
        let counts = each(&memory, MODEL, &mut |section, row| {
            seen.push((section, row))
        });
        assert_eq!(counts, (2, 3));
        assert_eq!(seen, [(0, 0x50_0000), (0, 0x50_0100), (1, 0x50_0200)]);
        memory.put_u32(MODEL + MODEL_SECTIONS, MOST_SECTIONS + 1);
        assert_eq!(each(&memory, MODEL, &mut |_, _| ()), (0, 0));
    }
}

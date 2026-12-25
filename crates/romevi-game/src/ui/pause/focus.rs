// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The row of the Settings screen the player is on, as the game itself keeps it.
//!
//! The screen's list writes the number of its focused row to the page each time it changes
//! (`FocusedItemIndex` in the layout, [`PAGE_FOCUSED_ROW`]), and the game finds the row by it for
//! the panel beside the list (+0x239B480): over the shown sections of the page's rows model, in
//! their order, counting each row that is not hidden; headings do not count. The same is done
//! here. Nothing has to be remembered from an earlier message, so a tab whose only row had the
//! focus from the start is known too. Read in the game's code; it only reads, from any thread.

use super::code::{
    HIDDEN_ROW, MODEL_SECTION_ARRAY, MODEL_SECTIONS, PAGE_FOCUSED_ROW, PAGE_MODEL, ROW_LABEL,
    ROW_STATE, SECTION_BYTES, SECTION_ROW_ARRAY, SECTION_ROWS, SECTION_SHOWN, SLOT,
};
use super::memory::Memory;

/// The most sections of a tab, and rows of a section, that are believed.
const MOST_SECTIONS: u32 = 64;
const MOST_SECTION_ROWS: u32 = 512;

/// The label of the row the player is on in the Settings page at `page`.
pub(super) fn label(memory: &impl Memory, page: u64) -> Option<u32> {
    let mut left = memory.u32(page + PAGE_FOCUSED_ROW)?;
    let model = page + PAGE_MODEL;
    let sections = memory
        .u32(model + MODEL_SECTIONS)
        .filter(|&sections| sections <= MOST_SECTIONS)?;
    let array = memory.pointer(model + MODEL_SECTION_ARRAY)?;
    for number in 0..sections {
        let section = array + u64::from(number) * SECTION_BYTES;
        if memory.u8(section + SECTION_SHOWN)? != 1 {
            continue;
        }
        let rows = memory
            .u32(section + SECTION_ROWS)
            .filter(|&rows| rows <= MOST_SECTION_ROWS)?;
        for index in 0..rows {
            let place = memory.pointer(section + SECTION_ROW_ARRAY)? + u64::from(index) * SLOT;
            let row = memory.pointer(place)?;
            if memory.u8(row + ROW_STATE)? == HIDDEN_ROW {
                continue;
            }
            if left == 0 {
                return memory.u32(row + ROW_LABEL);
            }
            left -= 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    const PAGE: u64 = 0x10_0000;
    const SECTIONS: u64 = 0x20_0000;
    const ROWS: u64 = 0x30_0000;
    /// Between the rows of two made sections, and between two rows.
    const SECTION_STEP: u64 = 0x1_0000;
    const ROW_STEP: u64 = 0x100;
    /// Where a made section's rows are, after the array of pointers to them.
    const FIRST_ROW: u64 = 0x1000;

    /// A page with these sections: whether each is shown, and its rows' labels and states.
    fn page(sections: &[(bool, &[(u32, u8)])]) -> Made {
        let mut memory = Made::default();
        let model = PAGE + PAGE_MODEL;
        memory.put_u32(model + MODEL_SECTIONS, sections.len() as u32);
        memory.put_u64(model + MODEL_SECTION_ARRAY, SECTIONS);
        for (number, (shown, rows)) in sections.iter().enumerate() {
            let section = SECTIONS + number as u64 * SECTION_BYTES;
            let array = ROWS + number as u64 * SECTION_STEP;
            memory.put(section + SECTION_SHOWN, &[u8::from(*shown)]);
            memory.put_u32(section + SECTION_ROWS, rows.len() as u32);
            memory.put_u64(section + SECTION_ROW_ARRAY, array);
            for (index, (label, state)) in rows.iter().enumerate() {
                let row = array + FIRST_ROW + index as u64 * ROW_STEP;
                memory.put_u64(array + index as u64 * SLOT, row);
                memory.put_u32(row + ROW_LABEL, *label);
                memory.put(row + ROW_STATE, &[*state]);
            }
        }
        memory
    }

    fn on(memory: &mut Made, focused: u32) -> Option<u32> {
        memory.put_u32(PAGE + PAGE_FOCUSED_ROW, focused);
        label(memory, PAGE)
    }

    #[test]
    fn the_only_row_of_a_tab_is_known_without_a_move_to_it() {
        let mut memory = page(&[(true, &[(7, 0)])]);
        assert_eq!(on(&mut memory, 0), Some(7));
        assert_eq!(on(&mut memory, 1), None);
        assert_eq!(on(&mut memory, u32::MAX), None, "no row has the focus");
    }

    #[test]
    fn rows_are_counted_as_the_game_counts_them() {
        let mut memory = page(&[
            (true, &[(10, 0), (11, HIDDEN_ROW), (12, 1)]),
            (false, &[(20, 0)]),
            (true, &[(30, 0)]),
        ]);
        let seen: Vec<_> = (0..4).map(|focused| on(&mut memory, focused)).collect();
        assert_eq!(seen, [Some(10), Some(12), Some(30), None]);
    }

    #[test]
    fn a_page_that_cannot_be_one_has_no_row() {
        let mut memory = page(&[(true, &[(7, 0)])]);
        memory.put_u32(PAGE + PAGE_MODEL + MODEL_SECTIONS, MOST_SECTIONS + 1);
        assert_eq!(on(&mut memory, 0), None, "too many sections");
        let mut memory = page(&[(true, &[(7, 0)])]);
        memory.put_u64(ROWS, 0x99_0000);
        assert_eq!(on(&mut memory, 0), None, "a row that is gone");
        assert_eq!(label(&Made::default(), PAGE), None);
    }
}

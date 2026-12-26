// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the three natives' cells say, as the framework keeps it: plain numbers read from the
//! cells, with no game behind them, so it is tested here.
//!
//! The cells as the natives' table gives the parameters: `_ALLOCATE_RENDER_TARGET(i0, i1, i2,
//! b3) -> int` read as `(width, height, format, flag) -> id`; `_UPDATE_RENDER_TARGET_ON_ENTITY(
//! entity, renderTargetIndex, i2)`, the entity in two cells, read as `(entity, index, id)`;
//! `_DEALLOCATE_RENDER_TARGET(renderTarget)`. Which cell is which needs checking in the game:
//! the trace switch logs every cell as it came.

/// The cells a call is read for: as many as the widest of the three takes.
pub const CELLS: usize = 4;

/// What one call of the three said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A target was made: its id (the native's answer), the size and format asked, the last flag.
    Asked {
        id: i32,
        width: u32,
        height: u32,
        format: u32,
        flag: bool,
        cells: [u64; CELLS],
    },
    /// Target `id` is on `entity` (as natives take it), at the entity's target `index`.
    Put {
        entity: u128,
        index: i32,
        id: i32,
        cells: [u64; CELLS],
    },
    /// Target `id` was let go.
    Freed { id: i32 },
}

/// The low half of a cell, as the game's `int`.
fn int(cell: u64) -> i32 {
    cell as u32 as i32
}

/// `_ALLOCATE_RENDER_TARGET`'s cells and its answer cell; none when the size is not a size.
pub fn asked(cells: [u64; CELLS], answer: u64) -> Option<Event> {
    let (width, height) = (cells[0] as u32, cells[1] as u32);
    (width != 0 && height != 0).then_some(Event::Asked {
        id: int(answer),
        width,
        height,
        format: cells[2] as u32,
        flag: cells[3] as u32 != 0,
        cells,
    })
}

/// `_UPDATE_RENDER_TARGET_ON_ENTITY`'s cells; none without an entity.
pub fn put(cells: [u64; CELLS]) -> Option<Event> {
    let entity = u128::from(cells[0]) | (u128::from(cells[1]) << 64);
    (entity != 0).then_some(Event::Put {
        entity,
        index: int(cells[2]),
        id: int(cells[3]),
        cells,
    })
}

/// `_DEALLOCATE_RENDER_TARGET`'s cells.
pub fn freed(cells: [u64; CELLS]) -> Event {
    Event::Freed { id: int(cells[0]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_allocation_is_its_size_format_and_answer() {
        let cells = [1024, 1024, 0x1D, 1];
        assert_eq!(
            asked(cells, 0xFFFF_FFFF_0000_0007),
            Some(Event::Asked {
                id: 7,
                width: 1024,
                height: 1024,
                format: 0x1D,
                flag: true,
                cells,
            })
        );
        assert_eq!(asked([0, 1024, 0, 0], 7), None);
        // Only the low half of a cell counts.
        let Some(Event::Asked { width, flag, .. }) = asked([0xAB_0000_0400, 64, 0, 1 << 32], 1)
        else {
            panic!("a size");
        };
        assert_eq!((width, flag), (1024, false));
    }

    #[test]
    fn a_put_names_the_entity_in_two_cells_then_the_index_and_the_id() {
        let cells = [0x0000_0001_0000_00A1, 0x2, 0, 0xFFFF_FFFF_FFFF_FFFF];
        assert_eq!(
            put(cells),
            Some(Event::Put {
                entity: 0x2_0000_0001_0000_00A1,
                index: 0,
                id: -1,
                cells,
            })
        );
        assert_eq!(put([0, 0, 0, 3]), None);
        assert_eq!(freed([9, 0, 0, 0]), Event::Freed { id: 9 });
    }
}

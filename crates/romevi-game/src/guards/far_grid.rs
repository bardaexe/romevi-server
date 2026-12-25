// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 5d596d1 with its pull
// request 61 (commit 227c25f): `mods/sixm/src/far_grid.rs` (`SPLIT`, `STOCK`, `OURS`, `put_in`
// and its test). Changed by the ROME VI contributors, 2026: the change is put in once at attach
// with the other guards, from the game image ROME VI attached and through its guarded read and
// the guards' patching (every other thread stopped); what came of it is an `Outcome` the
// framework logs; no tries per tick, no wait for a server's map.

//! Keeps the game from standing still for many seconds near the edge of its world.
//!
//! A job of the game's marks what the camera's box covers on a grid of 512 x 512 cells of 128 m,
//! out to 32,768 m each way. It first holds the box's corners to that square, its edges included,
//! but the grid ends just before its eastern and northern edge: a corner held to one of those two
//! gets the cell -1 (the western and southern edge are the first cells). The outline then goes
//! from corner to corner, and leaves out a side only when its *first* corner is -1. With the
//! second one off the grid, the cell's column and row are never written (the function at
//! [`SPLIT`] returns early), and the line runs towards whatever was on the stack: up to 2^31
//! steps, with the game's main thread waiting for the job (18 to 28 seconds, as FasterMP's
//! notes measured).
//!
//! The change is in that small function: instead of returning early, it keeps the cell's low 18
//! bits. A cell on the grid gives the same column and row as before; -1 becomes the grid's last
//! cell, at most 511 steps away. That is not always the cell the corner is nearest to, so such a
//! side can mark a few hundred cells too many, most of them empty sea.
//!
//! The function has two callers in this build: the outline (title+0x45D6A2 and 0x45D6AF), and the
//! grid's setup (title+0x1DF19B1), which splits a cell of the game's own list; those are on the
//! grid. Neither looks at what was in the two values before the call, so nothing relies on the
//! early return. The change needs no switch and holds no address of ours: it goes in for every
//! game and stays in.
//!
//! The offset and the bytes are FasterMP's; ROME VI read the function and its callers in this
//! build's own image. The exact bytes are checked first, and anything else is left as it is.
//! Whether the stall is gone can only be seen in the game.

use super::patch::{self, Read, Refused};
use super::place::{NOT_READABLE, Outcome, code};

/// The game's function `split(cell in ecx, *column in rdx, *row in r8)` (title+0x45DA40), which
/// turns a grid cell into its column and row.
pub const SPLIT: usize = 0x45_DA40;

/// The function's stock bytes, the whole of it:
///
/// ```text
/// cmp ecx, 3FFFFh ; ja end ; mov eax, ecx ; shr ecx, 9 ; and eax, 1FFh
/// mov [rdx], eax ; mov [r8], ecx ; end: ret
/// ```
pub const STOCK: [u8; 24] = [
    0x81, 0xF9, 0xFF, 0xFF, 0x03, 0x00, 0x77, 0x0F, 0x89, 0xC8, 0xC1, 0xE9, 0x09, 0x25, 0xFF, 0x01,
    0x00, 0x00, 0x89, 0x02, 0x41, 0x89, 0x08, 0xC3,
];

/// What replaces the compare and the early return (the first eight bytes):
/// `and ecx, 3FFFFh ; nop ; nop`. The rest of the function is left as it is.
pub const OURS: [u8; 8] = [0x81, 0xE1, 0xFF, 0xFF, 0x03, 0x00, 0x90, 0x90];

/// Why the change is not in when the function's code is not this build's.
const NOT_THIS_BUILD: Refused = "the code is not this build's";

/// Puts the change in over the game the runtime mapped (its base `base`). Call once, at attach.
pub(super) fn install(base: usize, read: Read<'_>) -> Outcome {
    bound(base + SPLIT, read)
}

/// Puts the change in over the function at `at`, if it is the stock function or ours already.
fn bound(at: usize, read: Read<'_>) -> Outcome {
    let now = code(read, at, STOCK.len());
    if now.is_empty() {
        return Outcome::Skipped(NOT_READABLE);
    }
    if now[..OURS.len()] == OURS && now[OURS.len()..] == STOCK[OURS.len()..] {
        return Outcome::AlreadyIn;
    }
    if now != STOCK {
        return Outcome::Skipped(NOT_THIS_BUILD);
    }
    // SAFETY: mapped code of the game's, compared above with the whole stock function and again
    // by `replace` while every other thread is stopped; the eight bytes written are two whole
    // instructions, and the function's later instructions stay where they were.
    match unsafe { patch::replace(at as *mut u8, &STOCK, &OURS, read) } {
        Ok(()) => Outcome::In,
        Err(why) => Outcome::Skipped(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `ja` at byte 6 of the stock function: its opcode and where its rel8 is.
    const JA_AT: usize = 6;
    const JA_SHORT: u8 = 0x77;
    /// `ret`.
    const RET: u8 = 0xC3;

    #[test]
    fn the_change_covers_the_compare_and_its_jump_only() {
        assert!(OURS.len() < STOCK.len());
        assert_eq!(STOCK[JA_AT], JA_SHORT);
        let after_jump = JA_AT + 2;
        assert_eq!(after_jump, OURS.len(), "the change ends where the jump did");
        let end = after_jump + usize::from(STOCK[JA_AT + 1]);
        assert_eq!(end, STOCK.len() - 1);
        assert_eq!(
            STOCK[end], RET,
            "the early return went to the function's ret"
        );
    }

    #[test]
    fn code_that_cannot_be_read_is_left_alone() {
        let unreadable = |_: usize, _: &mut [u8]| false;
        assert_eq!(bound(0x1000, &unreadable), Outcome::Skipped(NOT_READABLE));
    }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod run_tests {
    use super::super::kernel::{self, EXECUTE_READWRITE};
    use super::super::patch::tests::read_own;
    use super::*;

    const PAGE: usize = 4096;
    /// What the out arguments hold before a call: a value no cell gives.
    const UNWRITTEN: u32 = 0xDEAD;
    /// The grid's last column and row.
    const LAST: u32 = 511;

    /// The game's own bytes, run: what a corner off the grid gave, and gives now.
    #[test]
    fn a_corner_off_the_grid_ends_on_the_grid_and_others_stay() {
        // SAFETY: a page of our own, with a leaf function that writes its two out arguments.
        unsafe {
            let page = kernel::allocate(PAGE, EXECUTE_READWRITE);
            assert!(!page.is_null());
            std::ptr::copy_nonoverlapping(STOCK.as_ptr(), page, STOCK.len());
            kernel::flush(page, STOCK.len());
            let function: extern "win64" fn(u32, *mut u32, *mut u32) = std::mem::transmute(page);
            let split = |cell| {
                let (mut column, mut row) = (UNWRITTEN, UNWRITTEN);
                function(cell, &mut column, &mut row);
                (column, row)
            };
            let cells = [0, 1, 511, 512, 0x1_2345, 0x3_FFFF];
            let before = cells.map(split);
            assert_eq!(split(u32::MAX), (UNWRITTEN, UNWRITTEN), "the game's fault");
            assert_eq!(bound(page as usize, &read_own), Outcome::In);
            assert_eq!(cells.map(split), before);
            assert_eq!(split(u32::MAX), (LAST, LAST));
            assert_eq!(
                bound(page as usize, &read_own),
                Outcome::AlreadyIn,
                "a reloaded framework"
            );
            *page.add(20) ^= 1;
            assert_eq!(
                bound(page as usize, &read_own),
                Outcome::Skipped(NOT_THIS_BUILD),
                "another build is left alone"
            );
            kernel::free(page);
        }
    }
}

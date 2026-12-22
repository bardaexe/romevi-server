// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! A stream reference let go (`+0x4E7F170`): given a pointer to a handle (`rdx`), it marks the
//! handle empty (`0xFFFF`) and lowers the counts along the chain the handle names. It tests the
//! handle's liveness (`andn` at `+0x4E7F196`) and, on a dead one, makes its entry pointer null
//! (`xor eax,eax` at `+0x4E7F339`) and reads through it (`mov ebp,[rax+4]` at `+0x4E7F1A9`).
//!
//! The guard: a dead handle is marked empty as a live one is, and the function leaves through
//! its own epilogue (`+0x4E7F2F1`) without walking a chain it does not have. The function
//! answers nothing (both its callers, the tail jump at `+0x4E7F160`, whose caller treats
//! `0xFFFF` as empty, and `+0x5036A0E`, read no answer); `rdx` holds the handle's pointer from
//! the entry to the store at `+0x4E7F1C0`, which is where a live handle is marked.
//!
//! `+0x4E7F1A9` is a branch target inside the replaced bytes; its only source is the `jmp` at
//! `+0x4E7F33B`, which only the replaced `jne` reaches. The patch is put in before any title
//! thread runs, and with every other thread stopped and none inside the bytes, so nothing can be
//! on that way.

use super::code::{conditional, jump};
use super::plausible::{NOT_EQUAL, to};

/// The function, and the read that faults on a dead handle.
pub(crate) const RELEASE: usize = 0x4E7_F170;
pub(crate) const DEAD_READ: usize = 0x4E7_F1A9;

/// `jne +0x4E7F339; imul eax,[rsi+8]; add rax,[rsi]; mov ebp,[rax+4]`: the liveness branch and
/// the entry's read.
pub(crate) const LIVENESS_AT: usize = 0x4E7_F19C;
pub(crate) const LIVENESS_BYTES: [u8; 16] = [
    0x0F, 0x85, 0x97, 0x01, 0x00, 0x00, 0x0F, 0xAF, 0x46, 0x08, 0x48, 0x03, 0x06, 0x8B, 0x68, 0x04,
];
/// After them: the live handle's way on (`movabs r12, ...`).
pub(crate) const LIVENESS_RESUME: usize = 0x4E7_F1AC;
pub(crate) const LIVENESS_RESUME_BYTES: [u8; 2] = [0x49, 0xBC];
/// The function's prologue: eight pushes and `sub rsp,0x28`, which the epilogue undoes.
pub(crate) const PROLOGUE_BYTES: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28,
];
/// The function's epilogue: `add rsp,0x28`, the eight pops, `ret`.
pub(crate) const EPILOGUE: usize = 0x4E7_F2F1;
pub(crate) const EPILOGUE_BYTES: [u8; 17] = [
    0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F,
    0xC3,
];
/// The dead handle's way in the game: `xor eax,eax; jmp +0x4E7F1A9`.
pub(crate) const DEAD_WAY: usize = 0x4E7_F339;
pub(crate) const DEAD_WAY_BYTES: [u8; 7] = [0x31, 0xC0, 0xE9, 0x69, 0xFE, 0xFF, 0xFF];

/// The live handle's three instructions in [`LIVENESS_BYTES`], after the branch.
const LIVE: std::ops::Range<usize> = 6..16;
/// `mov dword [rdx], 0xFFFF`: the handle marked empty, as the function does at `+0x4E7F1C0`.
const MARK_EMPTY: [u8; 6] = [
    0xC7,
    0x02,
    EMPTY_HANDLE as u8,
    (EMPTY_HANDLE >> 8) as u8,
    0x00,
    0x00,
];

/// The stub: the liveness flags read first, as the `andn` left them; a dead handle marked empty
/// and the function left through `epilogue`; a live one goes on at `resume`.
pub(crate) fn stream(resume: usize, epilogue: usize) -> Vec<u8> {
    let mut code = Vec::new();
    let dead = conditional(&mut code, NOT_EQUAL);
    code.extend_from_slice(&LIVENESS_BYTES[LIVE]);
    code.extend_from_slice(&jump(resume));
    let empty = code.len();
    code.extend_from_slice(&MARK_EMPTY);
    code.extend_from_slice(&jump(epilogue));
    to(&mut code, &[dead], empty);
    code
}

/// The empty handle.
pub(crate) const EMPTY_HANDLE: u32 = 0xFFFF;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dead_way_is_the_one_the_guard_replaces() {
        let branch = i32::from_le_bytes(LIVENESS_BYTES[2..6].try_into().unwrap());
        assert_eq!(LIVENESS_AT as i64 + 6 + i64::from(branch), DEAD_WAY as i64);
        let back = i32::from_le_bytes(DEAD_WAY_BYTES[3..7].try_into().unwrap());
        assert_eq!(DEAD_WAY as i64 + 7 + i64::from(back), DEAD_READ as i64);
        assert_eq!(
            u32::from_le_bytes(MARK_EMPTY[2..6].try_into().unwrap()),
            EMPTY_HANDLE
        );
    }
}

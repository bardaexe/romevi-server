// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! The dependency walk (`+0x395D5B2`): a loop over an entity's dependants that lowers each one's
//! count (`lock dec word [rdx+0x1fe]`) and queues those that reach zero.
//!
//! The cause, read in the game: the adder (`+0x4ECE180`) raises the slot count
//! (`lock cmpxchg [rdi+0x172]`) before it stores the dependant's pointer into the slot, so a walk
//! on another thread can read a counted slot that is still empty. The guard reads an empty slot
//! again, a few times with `pause` between, and when it stays empty goes on to the next slot
//! without the decrement. A dependant skipped that way may keep one count too many: the in-game
//! check looks for entities that never leave.
//!
//! The loop's first load is its own branch target (the first byte replaced); the `jne` after the
//! replaced bytes reads the flags of the decrement, so nothing after it changes them. `r8` is
//! free here: it is written before it is read on the path after.

use super::code::jump;
use super::plausible::NOT_EQUAL;

/// `mov rdx,[rsi+rcx+0x178]; lock dec word [rdx+0x1fe]`.
pub(crate) const SLOT_AT: usize = 0x395_D5B2;
pub(crate) const SLOT_BYTES: [u8; 16] = [
    0x48, 0x8B, 0x94, 0x0E, 0x78, 0x01, 0x00, 0x00, 0x66, 0xF0, 0xFF, 0x8A, 0xFE, 0x01, 0x00, 0x00,
];
/// `jne`: a dependant whose count is not zero yet is not queued. Reads the decrement's flags.
pub(crate) const SLOT_RESUME: usize = 0x395_D5C2;
pub(crate) const SLOT_RESUME_BYTES: [u8; 2] = [0x75, 0x0A];
/// `add rcx,8`: the next slot.
pub(crate) const SLOT_NEXT: usize = 0x395_D5CE;
pub(crate) const SLOT_NEXT_BYTES: [u8; 4] = [0x48, 0x83, 0xC1, 0x08];

/// How many times an empty slot is read again before it is passed by.
pub(crate) const DEPENDENCY_SLOT_RETRIES: u32 = 64;

/// The slot's load and the decrement in [`SLOT_BYTES`].
const LOAD: std::ops::Range<usize> = 0..8;
const DECREMENT: std::ops::Range<usize> = 8..16;

/// `test rdx,rdx`.
const TEST_RDX: [u8; 3] = [0x48, 0x85, 0xD2];
/// `mov r8d, imm32`.
const LOAD_R8D: [u8; 2] = [0x41, 0xB8];
/// `pause`: the processor is told this is a wait for another thread.
const PAUSE: [u8; 2] = [0xF3, 0x90];
/// `dec r8d`.
const DECREMENT_R8D: [u8; 3] = [0x41, 0xFF, 0xC8];
/// A short `jne`, before its offset byte.
const SHORT_NOT_EQUAL: u8 = 0x75;

/// The stub: the slot read, again while it is empty; the decrement only on a dependant, with its
/// flags as the walk reads them at `resume`; still empty: `next`.
pub(crate) fn dependency(resume: usize, next: usize) -> Vec<u8> {
    let mut code = SLOT_BYTES[LOAD].to_vec();
    code.extend_from_slice(&TEST_RDX);
    let have = super::code::conditional(&mut code, NOT_EQUAL);
    code.extend_from_slice(&LOAD_R8D);
    code.extend_from_slice(&DEPENDENCY_SLOT_RETRIES.to_le_bytes());
    let again = code.len();
    code.extend_from_slice(&PAUSE);
    code.extend_from_slice(&SLOT_BYTES[LOAD]);
    code.extend_from_slice(&TEST_RDX);
    let found = super::code::conditional(&mut code, NOT_EQUAL);
    code.extend_from_slice(&DECREMENT_R8D);
    // jne again: a short branch back.
    let back = i8::try_from(again as isize - (code.len() + 2) as isize).expect("a short loop");
    code.extend_from_slice(&[SHORT_NOT_EQUAL, back as u8]);
    code.extend_from_slice(&jump(next));
    let decrement = code.len();
    code.extend_from_slice(&SLOT_BYTES[DECREMENT]);
    // From the decrement on, nothing changes the flags: `jmp [rip]` keeps them.
    code.extend_from_slice(&jump(resume));
    super::plausible::to(&mut code, &[have, found], decrement);
    code
}

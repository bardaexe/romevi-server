// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! The pending-creation sets' insert (`+0x20A34A0`). The game keeps the ids of the entities it
//! is still creating in three sets of `{u32 capacity, u32 count, u32 ids[100]}` (objects,
//! peds, vehicles: `entities/pending.rs` reads them). The insert looks the id up
//! (`+0x51C37D0`, which answers its index or -1) and appends a new one without a bounds check:
//! past the capacity it writes into the next set.
//!
//! The guard, at the insert's entry: the same steps and the same lookup; a new id in a full set
//! is dropped (counted) and the insert leaves through its own epilogue (`+0x20A34C1`), as it
//! does for an id the set holds already. The insert takes no lock (its callers hold the set's
//! lock around it and give it back after it returns), so that way out leaves nothing held.
//!
//! The replaced bytes end with the lookup's `call`: a thread in the lookup has the end of the
//! replaced bytes as its return address, which the patch allows.

use super::code::{call, conditional, jump};
use super::plausible::{ABOVE_OR_EQUAL, Register, load, to};

/// The insert: `push rsi; push rdi; sub rsp,0x28; mov rsi,rdx; mov edi,ecx; call` the lookup.
pub(crate) const INSERT_AT: usize = 0x20A_34A0;
pub(crate) const INSERT_BYTES: [u8; 16] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xD6, 0x89, 0xCF, 0xE8, 0x20, 0x03, 0x12, 0x03,
];
/// The lookup of an id in a set.
pub(crate) const LOOKUP: usize = 0x51C_37D0;
pub(crate) const LOOKUP_BYTES: [u8; 9] = [0x44, 0x8B, 0x42, 0x04, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF];
/// After the call: `test eax,eax; jns` the exit, then the unchecked append.
pub(crate) const INSERT_RESUME: usize = 0x20A_34B0;
pub(crate) const INSERT_RESUME_BYTES: [u8; 17] = [
    0x85, 0xC0, 0x79, 0x0D, 0x8B, 0x46, 0x04, 0x8D, 0x48, 0x01, 0x89, 0x4E, 0x04, 0x89, 0x7C, 0x86,
    0x08,
];
/// The insert's epilogue: `add rsp,0x28; pop rdi; pop rsi; ret`.
pub(crate) const INSERT_EXIT: usize = 0x20A_34C1;
pub(crate) const INSERT_EXIT_BYTES: [u8; 7] = [0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xC3];

/// The steps before the call in [`INSERT_BYTES`].
const BEFORE_CALL: std::ops::Range<usize> = 0..11;
/// `test eax,eax`.
const TEST_EAX: [u8; 2] = [0x85, 0xC0];
/// `jns` (near form, second byte).
const NOT_SIGN: u8 = 0x89;
/// `mov ecx,[rsi+4]; cmp ecx,[rsi]`: the count against the capacity.
const COUNT_AGAINST_CAPACITY: [u8; 5] = [0x8B, 0x4E, 0x04, 0x3B, 0x0E];
/// `lock inc qword [rax]`.
const COUNT: [u8; 4] = [0xF0, 0x48, 0xFF, 0x00];

/// The stub: the insert's steps and lookup, then a new id in a full set dropped (counted at
/// `dropped`, a u64 that lives as long as the process) and the insert left at `exit`; anything
/// else goes on at `resume`, which tests the lookup's answer again.
pub(crate) fn insert(lookup: usize, resume: usize, exit: usize, dropped: usize) -> Vec<u8> {
    let mut code = INSERT_BYTES[BEFORE_CALL].to_vec();
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&TEST_EAX);
    let held = conditional(&mut code, NOT_SIGN);
    code.extend_from_slice(&COUNT_AGAINST_CAPACITY);
    let full = conditional(&mut code, ABOVE_OR_EQUAL);
    let go_on = code.len();
    code.extend_from_slice(&jump(resume));
    let drop = code.len();
    load(&mut code, Register::Rax, dropped as u64);
    code.extend_from_slice(&COUNT);
    code.extend_from_slice(&jump(exit));
    to(&mut code, &[held], go_on);
    to(&mut code, &[full], drop);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_replaced_call_is_the_lookup() {
        let displacement = i32::from_le_bytes(INSERT_BYTES[12..16].try_into().unwrap());
        assert_eq!(
            INSERT_RESUME as i64 + i64::from(displacement),
            LOOKUP as i64
        );
        assert_eq!(INSERT_AT + INSERT_BYTES.len(), INSERT_RESUME);
        let exit = INSERT_RESUME + 4 + usize::from(INSERT_RESUME_BYTES[3]);
        assert_eq!(exit, INSERT_EXIT);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! The ped pointer array (`+0x6F9A40`): two loops over a group's peds (`[rbx+0x78]`, count u16
//! at `+0x80`, kept at `[rsp+0x58]`) that read each ped's fields and call through its vtable,
//! directly (`call [rax+8]` at `+0x6F9B34`) and in the type check `+0x613B40` (`call [rax+8]` at
//! `+0x613B56`, reached through `+0x6FA320`, which gets the ped as `rdx` and passes it on as
//! `rcx`). The type check has no "nothing" answer, so the guards go on the loops' entry loads: an
//! entry whose pointer is not plausible, or whose vtable is outside the game's image, is passed
//! by to the loop's next entry.
//!
//! Each loop's entry load is the loop's own branch target (the first byte replaced: `+0x6F9B70`
//! and `+0x6F9D29` jump there); no other branch lands in the replaced bytes, which end before
//! the next one. `rax` and `rcx` are set in the replaced bytes, so the stub may use them first.

use super::code::jump;
use super::plausible::{Register, inside, pointer, to};

/// The type check whose call faults (in the function at `+0x6F9A40`).
pub(crate) const TYPE_CHECK_CALL: usize = 0x61_3B56;

/// Loop 1: `mov rax,[rsp+0x58]; movabs rcx,0x200000000000; mov r14,[rax+r12]`.
pub(crate) const FIRST_AT: usize = 0x6F_9AD6;
pub(crate) const FIRST_BYTES: [u8; 19] = [
    0x48, 0x8B, 0x44, 0x24, 0x58, 0x48, 0xB9, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x4E,
    0x8B, 0x34, 0x20,
];
/// After them: `mov eax,[r14+0xbd8]`.
pub(crate) const FIRST_RESUME: usize = 0x6F_9AE9;
pub(crate) const FIRST_RESUME_BYTES: [u8; 7] = [0x41, 0x8B, 0x86, 0xD8, 0x0B, 0x00, 0x00];
/// `add r12,8`: the next entry.
pub(crate) const FIRST_NEXT: usize = 0x6F_9B69;
pub(crate) const FIRST_NEXT_BYTES: [u8; 4] = [0x49, 0x83, 0xC4, 0x08];
/// `mov rax,[r14]`.
const FIRST_VTABLE: [u8; 3] = [0x49, 0x8B, 0x06];

/// Loop 2: `mov rax,[rsp+0x58]; movabs rcx,0x200000000000; mov r12,[rax+r14]`.
pub(crate) const SECOND_AT: usize = 0x6F_9C4C;
pub(crate) const SECOND_BYTES: [u8; 19] = [
    0x48, 0x8B, 0x44, 0x24, 0x58, 0x48, 0xB9, 0x00, 0x00, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x4E,
    0x8B, 0x24, 0x30,
];
/// After them: `mov byte [rsp+0x47],0`.
pub(crate) const SECOND_RESUME: usize = 0x6F_9C5F;
pub(crate) const SECOND_RESUME_BYTES: [u8; 5] = [0xC6, 0x44, 0x24, 0x47, 0x00];
/// `add r14,8`: the next entry.
pub(crate) const SECOND_NEXT: usize = 0x6F_9D1C;
pub(crate) const SECOND_NEXT_BYTES: [u8; 4] = [0x49, 0x83, 0xC6, 0x08];
/// `mov rax,[r12]`.
const SECOND_VTABLE: [u8; 4] = [0x49, 0x8B, 0x04, 0x24];

/// The array's load, the flag mask's, the entry's in a loop's bytes.
const ARRAY_LOAD: std::ops::Range<usize> = 0..5;
const MASK_LOAD: std::ops::Range<usize> = 5..15;
const ENTRY_LOAD: std::ops::Range<usize> = 15..19;

/// One loop, as its stub needs it.
pub(crate) struct Loop {
    pub(crate) bytes: [u8; 19],
    /// The register the entry is loaded into.
    pub(crate) entry: Register,
    /// `mov rax,[entry]`.
    pub(crate) vtable: &'static [u8],
}

pub(crate) const FIRST: Loop = Loop {
    bytes: FIRST_BYTES,
    entry: Register::R14,
    vtable: &FIRST_VTABLE,
};
pub(crate) const SECOND: Loop = Loop {
    bytes: SECOND_BYTES,
    entry: Register::R12,
    vtable: &SECOND_VTABLE,
};

/// The stub of one loop: the array and the entry tested, the entry's vtable inside `image`, the
/// flag mask loaded last; an entry that fails goes to `next`.
pub(crate) fn peds(
    each: &Loop,
    resume: usize,
    next: usize,
    image: std::ops::Range<usize>,
) -> Vec<u8> {
    let mut code = each.bytes[ARRAY_LOAD].to_vec();
    let mut failures = pointer(&mut code, Register::Rax, Register::Rcx);
    code.extend_from_slice(&each.bytes[ENTRY_LOAD]);
    failures.extend(pointer(&mut code, each.entry, Register::Rcx));
    code.extend_from_slice(each.vtable);
    failures.extend(inside(&mut code, Register::Rax, Register::Rcx, image));
    code.extend_from_slice(&each.bytes[MASK_LOAD]);
    code.extend_from_slice(&jump(resume));
    let skip = code.len();
    code.extend_from_slice(&jump(next));
    to(&mut code, &failures, skip);
    code
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! The listener list (`+0x4E98DD0`, a function with 1239 callers that tells every listener of a
//! list about an event). Its two loops read the list, the entry, the entry's vtable and the
//! vtable's slot `+8` without a check; a listener freed while still on the list ends the game
//! there. The guard replays the four loads with a test before each step and skips an entry that
//! fails it (the list is never written): the entry's pointer must be plausible and its vtable
//! inside the game's image.
//!
//! Each loop's first load is the loop's own branch target (allowed: it is the first byte
//! replaced); no other branch lands in the replaced bytes. After them the loop compares `rax`
//! (`cmp rax,r12` or `cmp rax,r15`), which sets the flags itself. `rdx` is free at the loads: it
//! is set before every call that reads it.

use super::code::jump;
use super::plausible::{Register, inside, pointer, to};

/// Loop 1 (index `r15`): `mov rax,[rdi]; mov rcx,[rax+r15*8]; mov rax,[rcx]; mov rax,[rax+8]`.
pub(crate) const FIRST_AT: usize = 0x4E9_8E10;
pub(crate) const FIRST_BYTES: [u8; 14] = [
    0x48, 0x8B, 0x07, 0x4A, 0x8B, 0x0C, 0xF8, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x40, 0x08,
];
/// `cmp rax,r12`, the loop's test of the slot it read.
pub(crate) const FIRST_RESUME: usize = 0x4E9_8E1E;
pub(crate) const FIRST_RESUME_BYTES: [u8; 3] = [0x4C, 0x39, 0xE0];
/// `inc r15`: the next entry.
pub(crate) const FIRST_NEXT: usize = 0x4E9_8E2A;
pub(crate) const FIRST_NEXT_BYTES: [u8; 3] = [0x49, 0xFF, 0xC7];

/// Loop 2 (index `rbx`), the same loads.
pub(crate) const SECOND_AT: usize = 0x4E9_8E60;
pub(crate) const SECOND_BYTES: [u8; 14] = [
    0x48, 0x8B, 0x07, 0x48, 0x8B, 0x0C, 0xD8, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x40, 0x08,
];
/// `cmp rax,r15`.
pub(crate) const SECOND_RESUME: usize = 0x4E9_8E6E;
pub(crate) const SECOND_RESUME_BYTES: [u8; 3] = [0x4C, 0x39, 0xF8];
/// `inc rbx`.
pub(crate) const SECOND_NEXT: usize = 0x4E9_8E7A;
pub(crate) const SECOND_NEXT_BYTES: [u8; 3] = [0x48, 0xFF, 0xC3];

/// Where in a loop's bytes each load is: the list, the entry, its vtable, the slot.
const LIST_LOAD: std::ops::Range<usize> = 0..3;
const ENTRY_LOAD: std::ops::Range<usize> = 3..7;
const VTABLE_LOAD: std::ops::Range<usize> = 7..10;
const SLOT_LOAD: std::ops::Range<usize> = 10..14;

/// The stub of one loop (`bytes`, its four loads): each pointer tested before it is read
/// through; an entry that fails goes to `next` without its call. `image`: where the game's
/// image lies, which every vtable is inside.
pub(crate) fn listener(
    bytes: &[u8; 14],
    resume: usize,
    next: usize,
    image: std::ops::Range<usize>,
) -> Vec<u8> {
    let mut code = bytes[LIST_LOAD].to_vec();
    let mut failures = pointer(&mut code, Register::Rax, Register::Rdx);
    code.extend_from_slice(&bytes[ENTRY_LOAD]);
    failures.extend(pointer(&mut code, Register::Rcx, Register::Rdx));
    code.extend_from_slice(&bytes[VTABLE_LOAD]);
    failures.extend(inside(&mut code, Register::Rax, Register::Rdx, image));
    code.extend_from_slice(&bytes[SLOT_LOAD]);
    code.extend_from_slice(&jump(resume));
    let skip = code.len();
    code.extend_from_slice(&jump(next));
    to(&mut code, &failures, skip);
    code
}

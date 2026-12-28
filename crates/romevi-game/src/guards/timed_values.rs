// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! A table of named values, some of which change with the time of day. `+0x4BD60` answers an
//! entry's value (a float in `xmm0`), `+0x4BE40` its colour: for an entry marked "timed" they
//! add the variant's offset to the item's array of variants (`[rdx+r8+0x18]`) and read through
//! it, without a look at the array. An item without variants has none (the fault, a read of
//! `0x14` at `+0x4BE1A`, seen once two seconds after a player was moved five kilometres; the
//! colour reads the same way at `+0x4BFF4`, and callers ask for both of the same entry).
//!
//! The guards: without the array, the value leaves through the function's end (`+0x4BE2E`) with
//! the 1.0 it has set in `xmm0` for an entry it does not know (`+0x4BDD5`), and the colour takes
//! its "no colour of its own" way (`+0x4BEA3`, the table's default stored through `rcx`). With
//! the array both run the replaced instructions as they were, their `jne` included.
//!
//! The value's `add rsi,[rdx+r8+0x18]; test al,2; jne`, the colour's the same with `rdi` and a
//! near `jne`. Whether anything branches to the `test` or the `jne` needs reading, and so does
//! whether every way to the value's site passes the 1.0 at `+0x4BDD5`.

use super::checked::count;
use super::code::{jump, jump_from, land};

pub(crate) const VALUE_AT: usize = 0x4_BDFE;
pub(crate) const VALUE_FAULT: usize = 0x4_BE1A;
pub(crate) const VALUE_BYTES: [u8; 9] = [0x4A, 0x03, 0x74, 0x02, 0x18, 0xA8, 0x02, 0x75, 0x1F];
/// Where the `jne` goes, for an entry that is not timed: `add rsi,4; vmovss xmm0,[rsi]`, then
/// the function's end (`add rsp,0x20; pop rsi; ret`).
pub(crate) const VALUE_FIXED: usize = 0x4_BE26;
pub(crate) const VALUE_FIXED_BYTES: [u8; 14] = [
    0x48, 0x83, 0xC6, 0x04, 0xC5, 0xFA, 0x10, 0x06, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3,
];
/// The function's end, inside [`VALUE_FIXED_BYTES`].
pub(crate) const VALUE_END: usize = 0x4_BE2E;
/// `vmovaps xmm0,xmm1`: the 1.0 of an entry it does not know.
pub(crate) const VALUE_ONE: usize = 0x4_BDD5;
pub(crate) const VALUE_ONE_BYTES: [u8; 4] = [0xC5, 0xF8, 0x28, 0xC1];

pub(crate) const COLOUR_AT: usize = 0x4_BED4;
pub(crate) const COLOUR_FAULT: usize = 0x4_BFF4;
pub(crate) const COLOUR_BYTES: [u8; 13] = [
    0x4A, 0x03, 0x7C, 0x02, 0x18, 0xA8, 0x02, 0x0F, 0x85, 0x20, 0x01, 0x00, 0x00,
];
/// Where its `jne` goes: `mov eax,[rdi+0xC]; jmp` to the store.
pub(crate) const COLOUR_FIXED: usize = 0x4_C001;
pub(crate) const COLOUR_FIXED_BYTES: [u8; 4] = [0x8B, 0x47, 0x0C, 0xE9];
/// No colour of its own: `mov eax,[rip+...]` (the default), then, six bytes on, the store and
/// the function's end (`mov [rcx],eax; add rsp,0x20; pop rbx; pop rdi; pop rsi; ret`).
pub(crate) const COLOUR_DEFAULT: usize = 0x4_BEA3;
pub(crate) const COLOUR_DEFAULT_BYTES: [u8; 2] = [0x8B, 0x05];
pub(crate) const COLOUR_STORE: usize = 0x4_BEA9;
pub(crate) const COLOUR_STORE_BYTES: [u8; 10] =
    [0x89, 0x01, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3];

/// How many of the replaced bytes are the `add` and the `test`, before the `jne`.
const ADD_AND_TEST: usize = 7;
/// `cmp qword [rdx+r8+0x18],0`: the array the `add` reads, tested first.
const NO_ARRAY: [u8; 6] = [0x4A, 0x83, 0x7C, 0x02, 0x18, 0x00];
/// `jz`, `jnz` (short forms).
const ZERO: u8 = 0x74;
const NOT_ZERO: u8 = 0x75;

/// [`VALUE_AT`] in the title at `base`: no array, the value of an unknown entry.
pub(crate) fn value(base: usize, counter: usize) -> Vec<u8> {
    let back = base + VALUE_AT + VALUE_BYTES.len();
    timed(
        &VALUE_BYTES,
        back,
        base + VALUE_FIXED,
        base + VALUE_END,
        counter,
    )
}

/// [`COLOUR_AT`] in the title at `base`: no array, no colour of its own.
pub(crate) fn colour(base: usize, counter: usize) -> Vec<u8> {
    let back = base + COLOUR_AT + COLOUR_BYTES.len();
    timed(
        &COLOUR_BYTES,
        back,
        base + COLOUR_FIXED,
        base + COLOUR_DEFAULT,
        counter,
    )
}

/// The stub of both: the array tested; with it the `add`, the `test` and the `jne` to `fixed`,
/// else on to `back`; without it a count and on to `missing`.
pub(crate) fn timed(
    replaced: &[u8],
    back: usize,
    fixed: usize,
    missing: usize,
    counter: usize,
) -> Vec<u8> {
    let mut code = NO_ARRAY.to_vec();
    let none = jump_from(&mut code, ZERO);
    code.extend_from_slice(&replaced[..ADD_AND_TEST]);
    let not_timed = jump_from(&mut code, NOT_ZERO);
    code.extend_from_slice(&jump(back));
    land(&mut code, not_timed);
    code.extend_from_slice(&jump(fixed));
    land(&mut code, none);
    count(&mut code, counter);
    code.extend_from_slice(&jump(missing));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branches_go_where_the_ways_are() {
        let value_branch = VALUE_AT + VALUE_BYTES.len() + usize::from(VALUE_BYTES[8]);
        assert_eq!(value_branch, VALUE_FIXED);
        assert!(VALUE_FIXED < VALUE_END && VALUE_END < VALUE_FIXED + VALUE_FIXED_BYTES.len());
        let far = i32::from_le_bytes(COLOUR_BYTES[9..].try_into().unwrap());
        assert_eq!(COLOUR_AT + COLOUR_BYTES.len() + far as usize, COLOUR_FIXED);
        assert_eq!(COLOUR_DEFAULT + 6, COLOUR_STORE);
    }
}

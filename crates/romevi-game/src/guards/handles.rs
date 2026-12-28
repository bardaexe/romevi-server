// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! An entity's handle list, swept while it shrinks. Called from the entity update, the sweep
//! (`+0x55056B0`) walks the list (12-byte entries at `[rcx+0x150]`) backwards, with the entries
//! still to visit in `r14d`. Taking out a dead entry, it reads the count again (in `eax`) and
//! moves the last entry into the dead one's place. What it calls inside the loop can empty or
//! shrink the same list, so the count can be below the entries still to visit: at 0 the index
//! `count - 1` is `0xFFFFFFFF` and the read lands far past the list (the fault, at
//! `+0x55057FF`, seen in a test with two players and many street people, and by one player).
//!
//! The guard: a count below `r14d` leaves the sweep through its own end (`+0x550577F`), as when
//! the walk is done, since every entry it still had to visit is past the list's end now. With
//! the count as before, the replaced instructions run as they were; the flags are kept for them.
//!
//! `mov rdx,[rcx+0x150]; dec eax; lea rax,[rax+rax*2]`. Whether anything branches to the `dec`
//! or the `lea` needs reading.

use super::checked::{POP_FLAGS, PUSH_FLAGS, count};
use super::code::{jump, jump_from, land};

pub(crate) const SWEEP_AT: usize = 0x550_57F2;
pub(crate) const SWEEP_FAULT: usize = 0x550_57FF;
pub(crate) const SWEEP_BYTES: [u8; 13] = [
    0x48, 0x8B, 0x91, 0x50, 0x01, 0x00, 0x00, 0xFF, 0xC8, 0x48, 0x8D, 0x04, 0x40,
];
/// `mov r8d,[rdx+rax*4+8]`: the last entry's read.
pub(crate) const SWEEP_NEXT: [u8; 5] = [0x44, 0x8B, 0x44, 0x82, 0x08];
/// The sweep's end: `vmovaps xmm6,[rsp+0x8D0]`, the first of its restores.
pub(crate) const SWEEP_END: usize = 0x550_577F;
pub(crate) const SWEEP_END_BYTES: [u8; 9] = [0xC5, 0xF8, 0x28, 0xB4, 0x24, 0xD0, 0x08, 0x00, 0x00];

/// `cmp eax,r14d`.
const COUNT_AGAINST_LEFT: [u8; 3] = [0x44, 0x39, 0xF0];
/// `jb` (short form).
const BELOW: u8 = 0x72;

/// [`SWEEP_AT`]: a count below the entries still to visit ends the sweep.
pub(crate) fn sweep(back: usize, end: usize, counter: usize) -> Vec<u8> {
    let mut code = vec![PUSH_FLAGS];
    code.extend_from_slice(&COUNT_AGAINST_LEFT);
    let shrunk = jump_from(&mut code, BELOW);
    code.push(POP_FLAGS);
    code.extend_from_slice(&SWEEP_BYTES);
    code.extend_from_slice(&jump(back));
    land(&mut code, shrunk);
    code.push(POP_FLAGS);
    count(&mut code, counter);
    code.extend_from_slice(&jump(end));
    code
}

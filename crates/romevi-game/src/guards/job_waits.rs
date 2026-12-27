// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! A thread that waits for the game's jobs borrows one of a few wait slots and gives it back
//! when its jobs are done. The search for a free slot (`+0xC69450`, the pool in `rcx`: the
//! number of slots at `+4`, the slots at `+8`) goes through them once and stops the game
//! (`int3` at `+0xC69488`) when all are taken, though every wait gives its slot back a moment
//! later (seen once, ten seconds after a player was moved into a new session, in a stretch of
//! long frames).
//!
//! The guard: with every slot taken, the thread sleeps a millisecond (`Sleep`, the system's own,
//! so a stub outlives a reload of the framework) and searches again from the start. The search
//! reads nothing but `rcx`, which the stub keeps, and sets every other register it uses before
//! it uses it; the guard goes in only while the whole search up to the `int3` is this build's.
//! The registers the system's `Sleep` may change and the search does not set (`r11`,
//! `xmm0`-`xmm5`) are kept too. A pool with no slots at all still stops the game (an `int3` in
//! the stub), as before. Slots that never come free leave the thread waiting, a millisecond at a
//! time: the framework's stall sampler reports where the game stands then.
//!
//! The `int3` and the instruction after it (`mov rdx,[rcx+8]`, reached only after the `int3`):
//! no branch of the search lands inside them.

use super::checked::count;
use super::code::{call, conditional, jump, near_target};

/// The search, and its bytes up to the `int3`.
pub(crate) const SEARCH: usize = 0xC6_9450;
pub(crate) const SEARCH_BYTES: [u8; 56] = [
    0x83, 0x79, 0x04, 0x00, 0x7E, 0x32, 0x45, 0x31, 0xC0, 0x41, 0xB9, 0x01, 0x00, 0x00, 0x00, 0x45,
    0x31, 0xD2, 0x48, 0x8B, 0x51, 0x08, 0x31, 0xC0, 0xF0, 0x46, 0x0F, 0xB1, 0x4C, 0x02, 0x10, 0x75,
    0x07, 0x4C, 0x01, 0xC2, 0x48, 0x89, 0xD0, 0xC3, 0x48, 0x63, 0x41, 0x04, 0x49, 0xFF, 0xC2, 0x49,
    0x83, 0xC0, 0x18, 0x49, 0x39, 0xC2, 0x7C, 0xDA,
];
/// The `int3` where all slots are taken, and the instruction after it.
pub(crate) const FULL_AT: usize = 0xC6_9488;
pub(crate) const FULL_BYTES: [u8; 5] = [0xCC, 0x48, 0x8B, 0x51, 0x08];
/// `jmp` back into the search.
pub(crate) const FULL_NEXT: [u8; 2] = [0xEB, 0xE5];

/// `cmp dword [rcx+4],0`: the pool's number of slots, as the search's first test.
const NO_SLOTS: [u8; 4] = [0x83, 0x79, 0x04, 0x00];
/// `jle`, as the second byte of its near form.
const LESS_OR_EQUAL: u8 = 0x8E;
/// `push rcx; push r11`, and `pop r11; pop rcx`.
const KEEP: [u8; 3] = [0x51, 0x41, 0x53];
const GIVE_BACK: [u8; 3] = [0x41, 0x5B, 0x59];
/// The stack the stub takes: the call's 32 bytes of shadow space, six `xmm` registers and 8
/// bytes that align the stack for the call (the search is entered by a call and pushes
/// nothing, and the stub pushes two registers).
const FRAME: u8 = 0x88;
/// Where the kept `xmm` registers are on that stack, and how many.
const XMM_AT: u8 = 0x20;
const XMM_KEPT: u8 = 6;
/// `int3`: the game's own stop.
const STOP: u8 = 0xCC;
/// `mov ecx,1`: how many milliseconds `Sleep` waits.
const ONE_MILLISECOND: [u8; 5] = [0xB9, 1, 0, 0, 0];

/// The `xmm` registers kept on the stack: `movups [rsp+...],xmmN` (`store`) or back.
fn xmm(code: &mut Vec<u8>, store: bool) {
    for register in 0..XMM_KEPT {
        let opcode = if store { 0x11 } else { 0x10 };
        let place = XMM_AT + register * 0x10;
        // ModRM: a byte's offset from a SIB of `rsp`, the register in its middle field.
        code.extend_from_slice(&[0x0F, opcode, 0x44 | register << 3, 0x24, place]);
    }
}

/// [`FULL_AT`]: a pool with every slot taken is waited for, a millisecond at a time, through
/// `sleep` (the system's `Sleep`), and searched again from `search`.
pub(crate) fn wait(search: usize, sleep: usize, counter: usize) -> Vec<u8> {
    let mut code = NO_SLOTS.to_vec();
    let none = conditional(&mut code, LESS_OR_EQUAL);
    code.extend_from_slice(&KEEP);
    code.extend_from_slice(&[0x48, 0x81, 0xEC, FRAME, 0, 0, 0]); // sub rsp,FRAME
    xmm(&mut code, true);
    code.extend_from_slice(&ONE_MILLISECOND);
    code.extend_from_slice(&call(sleep));
    xmm(&mut code, false);
    code.extend_from_slice(&[0x48, 0x81, 0xC4, FRAME, 0, 0, 0]); // add rsp,FRAME
    code.extend_from_slice(&GIVE_BACK);
    count(&mut code, counter);
    code.extend_from_slice(&jump(search));
    let stop = code.len();
    near_target(&mut code, none, stop);
    code.push(STOP);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_comes_to_the_stop_when_it_has_no_slots_and_when_it_is_through() {
        // `jle` at +4 and `jl` at its end, both short.
        let first = SEARCH + 6 + usize::from(SEARCH_BYTES[5]);
        assert_eq!(first, FULL_AT);
        assert_eq!(SEARCH + SEARCH_BYTES.len(), FULL_AT);
        assert_eq!(SEARCH_BYTES[..4], NO_SLOTS);
    }

    #[test]
    fn the_stack_is_aligned_for_the_call() {
        // Entered 8 bytes below a 16-byte boundary (the search's return address): the two
        // pushes and the frame make it a boundary again.
        let pushes = 2 * size_of::<u64>();
        assert_eq!((size_of::<u64>() + pushes + usize::from(FRAME)) % 16, 0);
        assert!(usize::from(XMM_AT + XMM_KEPT * 0x10) <= usize::from(FRAME));
    }
}

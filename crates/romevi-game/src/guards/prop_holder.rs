// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! A prop a person held in a scenario (a bottle, a cup) that is let go after the person was
//! removed: reported once, in a public crash report of this build, right after a person in a
//! scenario was removed. The function that lets the prop go (around `+0x197B340`) keeps the
//! person who held it in `rdi` and, on both of its ways to `+0x197B407`, reads a byte of that
//! person without a look; a person who is gone leaves `rdi` empty there (the fault).
//!
//! The site is the `test rax,rax; je` that leads one of those ways to the fault. The stub tests
//! the holder first: without one it counts once and takes the function's own way out
//! (`+0x197B56D`, which answers 0 and returns), so the prop is not let go that once. With a
//! holder it runs the replaced test as it was: on to the fault's instruction when `rax` is
//! empty, back after the site when not, with the flags the replaced test left. It keeps every
//! register.
//!
//! Put in by a near jump (`near_jumps`), over the bytes below and only while every row of bytes
//! after them, at the fault and at the way out is this build's too; on any other bytes it stays
//! out and the log says why.
//!
//! Not yet read in this build's own image: every byte here comes from a public crash report of
//! this build. Before it is relied on, someone with the game reads the function: the bytes of
//! every row; that no branch lands inside the five replaced bytes; that the way out is the
//! function's own exit for the stack and the saved registers as they are at the site; what the
//! `jne` at `+0x197B401` does with an empty holder; and that leaving early leaks nothing.

use super::checked::{TEST_RAX, ZERO, count};
use super::code::{jump, jump_from, land};
use super::near_jumps::{self, Around};
use super::sites::Site;

/// `test rax,rax; je` to [`HOLDER_FAULT`]: the site, five bytes. A public crash report of this
/// build; not yet read in this build's own image.
pub(crate) const HOLDER_AT: usize = 0x197_B3E1;
pub(crate) const HOLDER_BYTES: [u8; 5] = [0x48, 0x85, 0xC0, 0x74, 0x21];
/// `mov ecx,[rax+0x10]; mov edx,[rax+0x108]`: right after the site. A public crash report of
/// this build; not yet read in this build's own image.
pub(crate) const HOLDER_NEXT_AT: usize = 0x197_B3E6;
pub(crate) const HOLDER_NEXT: [u8; 9] = [0x8B, 0x48, 0x10, 0x8B, 0x90, 0x08, 0x01, 0x00, 0x00];
/// `lea rbx,[rsp+0x3C]; mov r8,rbx`. A public crash report of this build; not yet read in this
/// build's own image.
pub(crate) const HOLDER_ARGUMENTS_AT: usize = 0x197_B3EF;
pub(crate) const HOLDER_ARGUMENTS: [u8; 8] = [0x48, 0x8D, 0x5C, 0x24, 0x3C, 0x49, 0x89, 0xD8];
/// `xor eax,eax; test byte [rbx],4; jne` (near): the other way to the fault falls through it.
/// A public crash report of this build; not yet read in this build's own image.
pub(crate) const HOLDER_ANSWER_AT: usize = 0x197_B3FC;
pub(crate) const HOLDER_ANSWER: [u8; 7] = [0x31, 0xC0, 0xF6, 0x03, 0x04, 0x0F, 0x85];
/// `movzx ebx,byte [rdi+0x30]`: the read of the holder that faults. A public crash report of
/// this build; not yet read in this build's own image.
pub(crate) const HOLDER_FAULT: usize = 0x197_B407;
pub(crate) const HOLDER_FAULT_BYTES: [u8; 4] = [0x0F, 0xB6, 0x5F, 0x30];
/// `xor eax,eax; add rsp,0x40; pop rbx; pop rbp; pop rdi; pop rsi; pop r14; ret`: the
/// function's own way out. A public crash report of this build; not yet read in this build's
/// own image.
pub(crate) const HOLDER_OUT: usize = 0x197_B56D;
pub(crate) const HOLDER_OUT_BYTES: [u8; 13] = [
    0x31, 0xC0, 0x48, 0x83, 0xC4, 0x40, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0xC3,
];

/// `test rdi,rdi`: the zero flag set when the holder is gone.
const TEST_HOLDER: [u8; 3] = [0x48, 0x85, 0xFF];

/// [`HOLDER_AT`]: without a holder, one more in the u64 at `counter` and on to `out`; with one,
/// the replaced test, then on to `fault` (the fault's instruction) when `rax` is empty, or to
/// `back`. Every register kept; the flags as the replaced test left them on both of its ways.
pub(crate) fn holder(back: usize, fault: usize, out: usize, counter: usize) -> Vec<u8> {
    let mut code = TEST_HOLDER.to_vec();
    let no_holder = jump_from(&mut code, ZERO);
    code.extend_from_slice(&TEST_RAX);
    let no_data = jump_from(&mut code, ZERO);
    code.extend_from_slice(&jump(back));
    land(&mut code, no_data);
    code.extend_from_slice(&jump(fault));
    land(&mut code, no_holder);
    count(&mut code, counter);
    code.extend_from_slice(&jump(out));
    code
}

/// The guard `name` for the title at `base`, counting in `counter`: it relies on every row
/// above.
pub(crate) fn site(name: &'static str, base: usize, counter: usize) -> Site {
    let back = base + HOLDER_AT + HOLDER_BYTES.len();
    let stub = holder(back, base + HOLDER_FAULT, base + HOLDER_OUT, counter);
    near_jumps::site(name, base + HOLDER_AT, &HOLDER_BYTES, stub)
        .around(base, HOLDER_NEXT_AT, &HOLDER_NEXT)
        .around(base, HOLDER_ARGUMENTS_AT, &HOLDER_ARGUMENTS)
        .around(base, HOLDER_ANSWER_AT, &HOLDER_ANSWER)
        .around(base, HOLDER_FAULT, &HOLDER_FAULT_BYTES)
        .around(base, HOLDER_OUT, &HOLDER_OUT_BYTES)
}

#[cfg(test)]
mod tests {
    use super::super::place::Outcome;
    use super::*;

    /// A made-up image base, and a made-up address for the counter.
    const BASE: usize = 0x1_4000_0000;
    const COUNTER: usize = 0x7FF0_0000_0000;

    /// Every row the guard reads, at its offset from the image base.
    fn rows() -> [(usize, &'static [u8]); 6] {
        [
            (HOLDER_AT, &HOLDER_BYTES),
            (HOLDER_NEXT_AT, &HOLDER_NEXT),
            (HOLDER_ARGUMENTS_AT, &HOLDER_ARGUMENTS),
            (HOLDER_ANSWER_AT, &HOLDER_ANSWER),
            (HOLDER_FAULT, &HOLDER_FAULT_BYTES),
            (HOLDER_OUT, &HOLDER_OUT_BYTES),
        ]
    }

    /// The function's bytes from the site to the end of its way out, with the byte at `changed`
    /// (an offset from the site) one higher.
    fn function(changed: Option<usize>) -> Vec<u8> {
        let mut code = vec![0xCC; HOLDER_OUT + HOLDER_OUT_BYTES.len() - HOLDER_AT];
        for (at, bytes) in rows() {
            code[at - HOLDER_AT..at - HOLDER_AT + bytes.len()].copy_from_slice(bytes);
        }
        if let Some(at) = changed {
            code[at] = code[at].wrapping_add(1);
        }
        code
    }

    /// The reads of the title's code, over `code` at the site.
    fn reader(code: Vec<u8>) -> impl Fn(usize, &mut [u8]) -> bool {
        let start = BASE + HOLDER_AT;
        move |at: usize, out: &mut [u8]| {
            let from = at.checked_sub(start);
            let Some(there) = from.and_then(|from| code.get(from..from + out.len())) else {
                return false;
            };
            out.copy_from_slice(there);
            true
        }
    }

    #[test]
    fn the_replaced_branch_goes_to_the_fault() {
        let branch = HOLDER_AT + HOLDER_BYTES.len() + usize::from(HOLDER_BYTES[4]);
        assert_eq!(branch, HOLDER_FAULT);
        assert_eq!(HOLDER_NEXT_AT, HOLDER_AT + HOLDER_BYTES.len());
        assert_eq!(HOLDER_NEXT_AT + HOLDER_NEXT.len(), HOLDER_ARGUMENTS_AT);
        assert!(HOLDER_ANSWER_AT + HOLDER_ANSWER.len() < HOLDER_FAULT);
        const { assert!(HOLDER_OUT > HOLDER_FAULT) };
    }

    #[test]
    fn it_goes_in_only_over_this_builds_bytes() {
        use near_jumps::{Found, found};
        let site = site("test", BASE, COUNTER);
        // Never one that matches in full is installed, which would write to the made-up address.
        assert_eq!(found(&reader(function(None)), &site), Found::Original);
        for (row, bytes) in rows() {
            for at in row - HOLDER_AT..row - HOLDER_AT + bytes.len() {
                let read = reader(function(Some(at)));
                let outcome = near_jumps::install(&read, BASE, &site);
                assert!(
                    matches!(outcome, Outcome::Skipped(_)),
                    "byte {at}: {outcome}"
                );
            }
        }
    }
}

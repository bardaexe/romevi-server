// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! Entities and cars that lack a part the game reads without looking: seven places, each seen
//! once in a player's crash report or on a test with two games while many cars and people were
//! made, moved or fastened to each other. Why the part is missing is not known. Each stub tests
//! the part and, without it, takes the way the function already has for a case like it; with
//! it, runs the replaced instructions as they were.
//!
//! Put in by a near jump (`near_jumps`), over the bytes below and only while the bytes after
//! them and at each way out are this build's too. Whether a branch elsewhere lands inside the
//! replaced bytes is said at each site; "needs reading" means it is to be read in this build's
//! image before the guard can be called checked.

use super::checked::{Checked, TEST_RCX, stub};

/// The entity update (`+0x395D660`) hands an entity (`rsi`) to `+0x3BE2840`, which calls
/// through the pointer at `+0x08` (its low four bits are tags) without a look (the fault, at
/// `+0x3BE2871`). The update already steps over that call for an entity whose byte at `+0x204`
/// has bit 2 set; one without the pointer now goes the same way and misses one update.
///
/// `test byte [rsi+0x204],2`: one instruction, so nothing lands inside it.
pub(crate) const UPDATE_AT: usize = 0x395_D732;
pub(crate) const UPDATE_FAULT: usize = 0x3BE_2871;
pub(crate) const UPDATE_BYTES: [u8; 7] = [0xF6, 0x86, 0x04, 0x02, 0x00, 0x00, 0x02];
/// `jne` over the call, to [`UPDATE_PAST`].
pub(crate) const UPDATE_NEXT: [u8; 2] = [0x75, 0x10];
/// Past the call: `cmp byte [rip+...]`.
pub(crate) const UPDATE_PAST: usize = 0x395_D74B;
pub(crate) const UPDATE_PAST_BYTES: [u8; 2] = [0x80, 0x3D];
/// `push rax; mov rax,[rsi+8]; and rax,-16; pop rax`: the zero flag set when the pointer is
/// nothing but its tags.
const UPDATE_TEST: [u8; 10] = [0x50, 0x48, 0x8B, 0x46, 0x08, 0x48, 0x83, 0xE0, 0xF0, 0x58];

/// [`UPDATE_AT`]: an entity without the pointer goes past the call.
pub(crate) fn update(back: usize, past: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &[],
        test: &UPDATE_TEST,
        then: &UPDATE_BYTES,
        missing: &[],
    };
    stub(&checked, back, past, counter)
}

/// A wheel's update looks something up in its car's instance (`+0x1119B0`, the instance in
/// `rcx`) and reads it at once, where a car can have none (the fault, a read of `0xB14`). The
/// lookup's "nothing found" (`+0x111A14`) is its answer then.
///
/// `cmp word [rcx+0xB14],0x10`: one instruction.
pub(crate) const WHEEL_AT: usize = 0x11_19BD;
pub(crate) const WHEEL_BYTES: [u8; 8] = [0x66, 0x83, 0xB9, 0x14, 0x0B, 0x00, 0x00, 0x10];
/// `jne` to [`WHEEL_NOTHING`].
pub(crate) const WHEEL_NEXT: [u8; 2] = [0x75, 0x4D];
/// `xor ebx,ebx; mov rax,rbx`: nothing found.
pub(crate) const WHEEL_NOTHING: usize = 0x11_1A14;
pub(crate) const WHEEL_NOTHING_BYTES: [u8; 5] = [0x31, 0xDB, 0x48, 0x89, 0xD8];

/// [`WHEEL_AT`]: a car without its instance has nothing to find.
pub(crate) fn wheel(back: usize, nothing: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &[],
        test: &TEST_RCX,
        then: &WHEEL_BYTES,
        missing: &[],
    };
    stub(&checked, back, nothing, counter)
}

/// Two setters of a car's controls (`+0x3D20500`, `+0x121DDE0`), given the car's control part
/// in `rcx`, write through it without a look (the faults, at `+0x3D2051F` and `+0x121DDFF`); a
/// car just made has none yet, and a script's siren native reaches the first. Without the part
/// they do nothing: the stub returns as the functions do (their `ret`), before anything is
/// pushed.
///
/// The functions' first instructions, `push r14; push rsi; push rdi; push rbp; push rbx`: a
/// function's start, which no code enters in the middle.
pub(crate) const SIREN_AT: usize = 0x3D2_0500;
pub(crate) const SIREN_FAULT: usize = 0x3D2_051F;
pub(crate) const SIREN_RETURN: usize = 0x3D2_0652;
pub(crate) const SIREN_TWIN_AT: usize = 0x121_DDE0;
pub(crate) const SIREN_TWIN_FAULT: usize = 0x121_DDFF;
pub(crate) const SIREN_TWIN_RETURN: usize = 0x121_DECF;
pub(crate) const SIREN_BYTES: [u8; 6] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53];
/// `sub rsp,0x90; lea rdi,[rsp+0x38]; mov rsi,rcx`.
pub(crate) const SIREN_NEXT: [u8; 15] = [
    0x48, 0x81, 0xEC, 0x90, 0x00, 0x00, 0x00, 0x48, 0x8D, 0x7C, 0x24, 0x38, 0x48, 0x89, 0xCE,
];
/// `ret`.
pub(crate) const RETURN_BYTES: [u8; 1] = [0xC3];

/// [`SIREN_AT`] or [`SIREN_TWIN_AT`]: no part, nothing set.
pub(crate) fn siren(back: usize, ret: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &[],
        test: &TEST_RCX,
        then: &SIREN_BYTES,
        missing: &[],
    };
    stub(&checked, back, ret, counter)
}

/// Fastening an entity to one in another place marks a part of the first (`+0x128ACF0`, the
/// part in `rcx`), which it can lack (the fault, a write at `0x60`). Most callers check that and
/// leave the call out; now the function does nothing without the part (its `ret`).
///
/// `mov byte [rcx+0x60],1; test dl,dl`, the function's start. Whether anything branches to the
/// `test` needs reading.
pub(crate) const MARK_AT: usize = 0x128_ACF0;
pub(crate) const MARK_BYTES: [u8; 6] = [0xC6, 0x41, 0x60, 0x01, 0x84, 0xD2];
/// `je` to [`MARK_RETURN`]; `mov rax,[rcx+0x10]`.
pub(crate) const MARK_NEXT: [u8; 6] = [0x74, 0x14, 0x48, 0x8B, 0x41, 0x10];
pub(crate) const MARK_RETURN: usize = 0x128_AD0C;

/// [`MARK_AT`]: no part, no mark.
pub(crate) fn mark(back: usize, ret: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &[],
        test: &TEST_RCX,
        then: &MARK_BYTES,
        missing: &[],
    };
    stub(&checked, back, ret, counter)
}

/// As the game makes a part of a new entity (`+0xBA49E0`) it asks the model for a bone's number
/// through a pointer that can be empty (the fault, a read of `4` at `+0xBA4B35`). The function
/// has a way for a model without that bone (a number of -1, to `+0xBA4B50`); an empty pointer
/// takes it, with -1 in `edx` as on that way.
///
/// `mov rax,[rax]; movsx edx,word [rax+4]`. Whether anything branches to the `movsx` needs
/// reading.
pub(crate) const BONE_AT: usize = 0xBA_4B32;
pub(crate) const BONE_FAULT: usize = 0xBA_4B35;
pub(crate) const BONE_BYTES: [u8; 7] = [0x48, 0x8B, 0x00, 0x0F, 0xBF, 0x50, 0x04];
/// How many of [`BONE_BYTES`] load the pointer.
const BONE_LOAD: usize = 3;
/// `cmp edx,-1; je` to [`BONE_NONE`].
pub(crate) const BONE_NEXT: [u8; 5] = [0x83, 0xFA, 0xFF, 0x74, 0x12];
/// `or byte [rbx+0x1BC],0x40`: the model has no such bone.
pub(crate) const BONE_NONE: usize = 0xBA_4B50;
pub(crate) const BONE_NONE_BYTES: [u8; 7] = [0x80, 0x8B, 0xBC, 0x01, 0x00, 0x00, 0x40];
/// `mov edx,-1`: the number of a bone the model does not have.
const NO_BONE: [u8; 5] = [0xBA, 0xFF, 0xFF, 0xFF, 0xFF];
/// `test rax,rax`.
const TEST_LOADED: [u8; 3] = [0x48, 0x85, 0xC0];

/// [`BONE_AT`]: an empty pointer is a model without the bone.
pub(crate) fn bone(back: usize, none: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &BONE_BYTES[..BONE_LOAD],
        test: &TEST_LOADED,
        then: &BONE_BYTES[BONE_LOAD..],
        missing: &NO_BONE,
    };
    stub(&checked, back, none, counter)
}

/// As the game places a car's bones (`+0x2EB40`, the car's part in `rcx`, each bone's offset in
/// `r14`) it clears a mark in each bone's matrix through the pointer at `+0x78` without a look
/// (the fault, a write at `+0x2F049`); a car seen once in a player's report, with many cars
/// about, had none. Without the matrices the stub takes the function's own way out
/// (`+0x2F751`), which restores what the function saved from `rbp`: the car's bones keep their
/// place for that frame.
///
/// `mov rcx,[rcx+0x78]; mov dword [rcx+r14+0x3C],0`: 13 bytes, under a far jump's 14, so only a
/// near jump fits. The stub changes the flags; the `cmp` after the site sets them again. Whether
/// a branch of the per-bone loop lands on the second instruction needs reading.
pub(crate) const BONES_AT: usize = 0x2_F045;
pub(crate) const BONES_FAULT: usize = 0x2_F049;
pub(crate) const BONES_BYTES: [u8; 13] = [
    0x48, 0x8B, 0x49, 0x78, 0x42, 0xC7, 0x44, 0x31, 0x3C, 0x00, 0x00, 0x00, 0x00,
];
/// `cmp byte [r11+rax*2+4],0`.
pub(crate) const BONES_NEXT: [u8; 6] = [0x41, 0x80, 0x7C, 0x43, 0x04, 0x00];
/// `vmovaps xmm6,[rbp+0x220]`: the function's way out, restoring from `rbp`.
pub(crate) const BONES_OUT: usize = 0x2_F751;
pub(crate) const BONES_OUT_BYTES: [u8; 8] = [0xC5, 0xF8, 0x28, 0xB5, 0x20, 0x02, 0x00, 0x00];
/// `cmp qword [rcx+0x78],0`: the zero flag set when the matrices are missing; every register
/// kept.
const BONES_TEST: [u8; 5] = [0x48, 0x83, 0x79, 0x78, 0x00];

/// [`BONES_AT`]: a car without its bones' matrices leaves the placing for this frame.
pub(crate) fn bones(back: usize, out: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &[],
        test: &BONES_TEST,
        then: &BONES_BYTES,
        missing: &[],
    };
    stub(&checked, back, out, counter)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a short branch of `next`, right after `bytes` at `at`, goes.
    fn short_branch(at: usize, bytes: &[u8], next: &[u8]) -> usize {
        at + bytes.len() + 2 + usize::from(next[1])
    }

    #[test]
    fn each_branch_after_a_site_goes_to_its_way_out() {
        assert_eq!(
            short_branch(UPDATE_AT, &UPDATE_BYTES, &UPDATE_NEXT),
            UPDATE_PAST
        );
        assert_eq!(
            short_branch(WHEEL_AT, &WHEEL_BYTES, &WHEEL_NEXT),
            WHEEL_NOTHING
        );
        assert_eq!(short_branch(MARK_AT, &MARK_BYTES, &MARK_NEXT), MARK_RETURN);
        // The bone's `je` comes after the three bytes of the `cmp`.
        let bone_branch = BONE_AT + BONE_BYTES.len() + 3 + 2 + usize::from(BONE_NEXT[4]);
        assert_eq!(bone_branch, BONE_NONE);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! Instance references (`+0x338190`): a function that looks an instance up and hands it out with
//! its reference count raised. Its fast path (`+0x33820A`) raises the count of what the lookup
//! (`+0x19B6170`) found without looking whether it found anything, and the release
//! (`+0x51F3820`) lowers the count of what it is given, also without a look. Three guards:
//!
//! - **A**, the fast path: no instance, no raise; the function answers the null it found (it
//!   returns `rbx`).
//! - **B**, the caller at `+0x51F3729`, which hands the answer to the setter (`+0x337A70`) and
//!   releases what the setter held: a null answer leaves through the caller's own early exit.
//!   The other caller of this shape (`+0x1B55BA6`) is not guarded: the branch back from
//!   `+0x1B55C57` lands at `+0x1B55B9C`, which leaves 10 bytes before its call, too few for the
//!   jump, and its way out passes a lock it holds.
//! - **C**, the release: a null is let go at once.
//!
//! Read before writing them: the caller at `+0xB737D` passes the answer to `+0xA84620`, which
//! gives it to `+0x51F37E0`, which tests it for null before it raises the count; it then
//! releases it (`+0xB7398`), which C covers. `+0x51F3770` passes its argument the same way. The
//! caller at `+0xB95C7` tests the answer itself.
//!
//! C replaces bytes with a branch target inside (`+0x51F3828`): its only source is the `je` at
//! `+0x51F3825`, inside the replaced bytes too, and the patch is checked with every other thread
//! stopped and none inside them.

use super::code::{call, conditional, jump};
use super::plausible::{EQUAL, Register, load, to};

/// The function, for the crash catalogue.
pub(crate) const REFERENCE: usize = 0x33_8190;

/// A: `mov rcx,[rsp+0x20]; lea rsi,[rsp+0x70]; lea r8,[rsp+0x40]`, the fast path's first loads.
pub(crate) const FAST_AT: usize = 0x33_820A;
pub(crate) const FAST_BYTES: [u8; 15] = [
    0x48, 0x8B, 0x4C, 0x24, 0x20, 0x48, 0x8D, 0x74, 0x24, 0x70, 0x4C, 0x8D, 0x44, 0x24, 0x40,
];
/// The rest of the fast path, after the replaced bytes: `lea r9,[rsp+0x78]; mov rdx,rsi`, the
/// lookup's call, `mov rbx,[rsi]`, the raise, `jmp` to the exit. The stub does all of it.
pub(crate) const FAST_REST_AT: usize = 0x33_8219;
pub(crate) const FAST_REST: [u8; 26] = [
    0x4C, 0x8D, 0x4C, 0x24, 0x78, 0x48, 0x89, 0xF2, 0xE8, 0x4A, 0xDF, 0x67, 0x01, 0x48, 0x8B, 0x1E,
    0x66, 0xF0, 0xFF, 0x43, 0x3A, 0xE9, 0x7B, 0x06, 0x00, 0x00,
];
/// The raise that faults on a missing instance.
pub(crate) const FAST_RAISE: usize = 0x33_8229;
/// The lookup.
pub(crate) const LOOKUP: usize = 0x19B_6170;
/// The function's exit: the saved vector registers back, `rbx` answered.
pub(crate) const EXIT: usize = 0x33_88AE;
pub(crate) const EXIT_BYTES: [u8; 9] = [0xC5, 0xF8, 0x28, 0xB4, 0x24, 0x80, 0x00, 0x00, 0x00];

/// Where in [`FAST_REST`] the two loads before the call are, and the load after it and the raise.
const BEFORE_CALL: std::ops::Range<usize> = 0..8;
const AFTER_CALL: std::ops::Range<usize> = 13..16;
const RAISE: std::ops::Range<usize> = 16..21;

/// `test rbx,rbx`, `test rax,rax`, `test rcx,rcx`.
const TEST_RBX: [u8; 3] = [0x48, 0x85, 0xDB];
const TEST_RAX: [u8; 3] = [0x48, 0x85, 0xC0];
const TEST_RCX: [u8; 3] = [0x48, 0x85, 0xC9];
/// `ret`.
const RETURN: u8 = 0xC3;

/// A's stub: the fast path, with the raise only on an instance found.
pub(crate) fn fast(lookup: usize, exit: usize) -> Vec<u8> {
    let mut code = FAST_BYTES.to_vec();
    code.extend_from_slice(&FAST_REST[BEFORE_CALL]);
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&FAST_REST[AFTER_CALL]);
    code.extend_from_slice(&TEST_RBX);
    let none = conditional(&mut code, EQUAL);
    code.extend_from_slice(&FAST_REST[RAISE]);
    let leave = code.len();
    code.extend_from_slice(&jump(exit));
    to(&mut code, &[none], leave);
    code
}

/// B: `test byte [rcx+0x1b9],8; jne +0x51F36FB; mov rax,[rip+disp]; mov rsi,rcx; mov rcx,rax`,
/// up to the caller's call of the function.
pub(crate) const CALLER_AT: usize = 0x51F_3713;
pub(crate) const CALLER_BYTES: [u8; 22] = [
    0xF6, 0x81, 0xB9, 0x01, 0x00, 0x00, 0x08, 0x75, 0xDF, 0x48, 0x8B, 0x05, 0xD5, 0xE5, 0x05, 0x04,
    0x48, 0x89, 0xCE, 0x48, 0x89, 0xC1,
];
/// The global the caller loads its first argument from: `+0x51F3723` (the end of the `mov`)
/// plus its displacement `0x0405E5D5`.
pub(crate) const CALLER_GLOBAL: usize = 0x925_1CF8;
/// The caller's call of the function, then `mov rcx,rsi; mov rdx,rax; call` the setter.
pub(crate) const CALLER_CALL: usize = 0x51F_3729;
pub(crate) const CALLER_CALL_BYTES: [u8; 16] = [
    0xE8, 0x62, 0x4A, 0x14, 0xFB, 0x48, 0x89, 0xF1, 0x48, 0x89, 0xC2, 0xE8, 0x37, 0x43, 0x14, 0xFB,
];
/// Where B resumes with an instance: `mov rcx,rsi; mov rdx,rax`, then the setter's call.
pub(crate) const CALLER_RESUME: usize = 0x51F_372E;
/// The caller's own early exit: `add rsp,0x20; pop rsi; ret`.
pub(crate) const CALLER_EARLY: usize = 0x51F_36FB;
pub(crate) const CALLER_EARLY_BYTES: [u8; 6] = [0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3];

/// The flag test, `mov rsi,rcx`, in [`CALLER_BYTES`].
const FLAG_TEST: std::ops::Range<usize> = 0..7;
const KEEP_RCX: std::ops::Range<usize> = 16..19;
/// `mov rcx,[rax]`.
const LOAD_RCX: [u8; 3] = [0x48, 0x8B, 0x08];

/// B's stub: the caller's steps with the global's absolute address, the call, and its early exit
/// on a null answer.
pub(crate) fn caller(global: usize, reference: usize, resume: usize, early: usize) -> Vec<u8> {
    let mut code = CALLER_BYTES[FLAG_TEST].to_vec();
    let flagged = conditional(&mut code, super::plausible::NOT_EQUAL);
    code.extend_from_slice(&CALLER_BYTES[KEEP_RCX]);
    load(&mut code, Register::Rax, global as u64);
    code.extend_from_slice(&LOAD_RCX);
    code.extend_from_slice(&call(reference));
    code.extend_from_slice(&TEST_RAX);
    let none = conditional(&mut code, EQUAL);
    code.extend_from_slice(&jump(resume));
    let leave = code.len();
    code.extend_from_slice(&jump(early));
    to(&mut code, &[flagged, none], leave);
    code
}

/// C: the release's first bytes, `lock dec word [rcx+0x3a]; je +1; ret; mov rax,[rcx];
/// test dl,dl; je +0x51F383A`.
pub(crate) const RELEASE_AT: usize = 0x51F_3820;
pub(crate) const RELEASE_BYTES: [u8; 15] = [
    0x66, 0xF0, 0xFF, 0x49, 0x3A, 0x74, 0x01, 0xC3, 0x48, 0x8B, 0x01, 0x84, 0xD2, 0x74, 0x0B,
];
/// After them: `mov rax,[rax]; mov edx,1; jmp rax`, the destroyer that frees.
pub(crate) const RELEASE_RESUME: usize = 0x51F_382F;
pub(crate) const RELEASE_RESUME_BYTES: [u8; 11] = [
    0x48, 0x8B, 0x00, 0xBA, 0x01, 0x00, 0x00, 0x00, 0x48, 0xFF, 0xE0,
];
/// `jmp [rax+8]`: the destroyer that does not free.
pub(crate) const RELEASE_KEEP: usize = 0x51F_383A;
pub(crate) const RELEASE_KEEP_BYTES: [u8; 4] = [0x48, 0xFF, 0x60, 0x08];

/// The decrement with its `je +1; ret`, then the vtable's load and the flag test.
const DECREMENT_AND_RETURN: std::ops::Range<usize> = 0..8;
const LOAD_AND_TEST: std::ops::Range<usize> = 8..13;

/// C's stub: a null returns at once; anything else runs as the release does.
pub(crate) fn release(resume: usize, keep: usize) -> Vec<u8> {
    let mut code = TEST_RCX.to_vec();
    let null = conditional(&mut code, EQUAL);
    // The decrement, `je +1` over the `ret`: the same in the stub as in the game.
    code.extend_from_slice(&RELEASE_BYTES[DECREMENT_AND_RETURN]);
    code.extend_from_slice(&RELEASE_BYTES[LOAD_AND_TEST]);
    let kept = conditional(&mut code, EQUAL);
    code.extend_from_slice(&jump(resume));
    let to_keep = code.len();
    code.extend_from_slice(&jump(keep));
    let leave = code.len();
    code.push(RETURN);
    to(&mut code, &[kept], to_keep);
    to(&mut code, &[null], leave);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_callers_global_is_where_its_displacement_points() {
        let displacement = i32::from_le_bytes(CALLER_BYTES[12..16].try_into().unwrap());
        let end_of_load = CALLER_AT + 16;
        assert_eq!(
            end_of_load as i64 + i64::from(displacement),
            CALLER_GLOBAL as i64
        );
    }

    #[test]
    fn the_calls_the_stubs_make_are_the_games() {
        let target = |at: usize, bytes: &[u8]| {
            at as i64 + 5 + i64::from(i32::from_le_bytes(bytes[1..5].try_into().unwrap()))
        };
        assert_eq!(target(FAST_REST_AT + 8, &FAST_REST[8..]), LOOKUP as i64);
        assert_eq!(target(CALLER_CALL, &CALLER_CALL_BYTES), REFERENCE as i64);
        assert_eq!(FAST_REST_AT + RAISE.start, FAST_RAISE);
        assert_eq!(FAST_AT + FAST_BYTES.len(), FAST_REST_AT);
    }
}

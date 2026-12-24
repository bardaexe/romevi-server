// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`sites.rs`,
// `code.rs`).

//! A person's health and its maximum. The maximum: `SET_PED_MAX_HEALTH` (`0xB0CBE62C0A09C873`,
//! handler `+0x4BD9830`) ends in `+0x1A448F0`, which looks the person's health record up (`mov ecx,[rsi+0x9c]; call
//! +0x5049640`, 0 for none), has one made when there is none (`+0x52A0C0`) and looks again. The
//! maker has several ways to refuse (which of them it is here is not known). The second answer is read all the same (`mov rax,[rax+0x20]`), and the game ends there. Seen
//! with the drivers of the game's own streets, a few seconds after a join.
//!
//! The guard tests the answer and takes the function's own way out, which it has for a record
//! without values: nothing is set.
//!
//! `SET_ENTITY_HEALTH` on a person comes to `+0x191D9B0`, which does the same with another maker
//! (`+0x1A61C00`) and reads the answer unchecked at `+0x191D9E0` before it jumps to its setter. It has
//! no way out of its own, so the guard's gives the function's frame back and returns.

use super::code::{JUMP_LEN, finish, jump, jump_from, land};
use super::sites::Site;

/// Where both lookups come together: `mov rax,[rax+0x20]; mov rcx,[rax+0x68]; test rcx,rcx;
/// je +0x1A44975; vmovaps xmm1,xmm6`.
pub(crate) const AT: usize = 0x1A4_4954;
pub(crate) const BYTES: [u8; 17] = [
    0x48, 0x8B, 0x40, 0x20, 0x48, 0x8B, 0x48, 0x68, 0x48, 0x85, 0xC9, 0x74, 0x14, 0xC5, 0xF8, 0x28,
    0xCE,
];
/// Where the function goes on with the record's values (`rcx`) and the maximum (`xmm1`): it gives its
/// frame back and jumps to the setter.
pub(crate) const RESUME: usize = 0x1A4_4965;
/// Its own way out with nothing set: `vmovaps xmm6,[rsp+0x50]; add rsp,0x60; pop rsi; ret`.
pub(crate) const OUT: usize = 0x1A4_4975;
const OUT_BYTES: [u8; 12] = [
    0xC5, 0xF8, 0x28, 0x74, 0x24, 0x50, 0x48, 0x83, 0xC4, 0x60, 0x5E, 0xC3,
];

/// `SET_ENTITY_HEALTH`'s place where both of its lookups come together: `vmovaps xmm2,xmm6; vmovaps
/// xmm6,[rsp+0x20]; mov rdx,[rax+8]`, and what follows (`mov rcx,[rax+0x20]; mov r9d,ebx; add rsp,0x38;
/// pop rbx; pop rsi`, then the jump to the setter), whose frame the way out gives back.
pub(crate) const HEALTH_AT: usize = 0x191_D9D6;
pub(crate) const HEALTH_BYTES: [u8; 14] = [
    0xC5, 0xF8, 0x28, 0xD6, 0xC5, 0xF8, 0x28, 0x74, 0x24, 0x20, 0x48, 0x8B, 0x50, 0x08,
];
const HEALTH_AFTER: [u8; 13] = [
    0x48, 0x8B, 0x48, 0x20, 0x41, 0x89, 0xD9, 0x48, 0x83, 0xC4, 0x38, 0x5B, 0x5E,
];
/// In [`HEALTH_BYTES`], the caller's `xmm6` given back; in [`HEALTH_AFTER`], the frame.
const HEALTH_SAVED: std::ops::Range<usize> = 4..10;
const HEALTH_FRAME: std::ops::Range<usize> = 7..13;
const RETURN: u8 = 0xC3;

/// `test rax,rax`, and the short `je` after it.
const TEST_RECORD: [u8; 3] = [0x48, 0x85, 0xC0];
const EQUAL: u8 = 0x74;
/// The steps in [`BYTES`]: to the values and their test, and the maximum for the setter.
const VALUES: std::ops::Range<usize> = 0..11;
const MAXIMUM: std::ops::Range<usize> = 13..17;

/// The stub: the replaced steps, with the test the game leaves out.
pub(crate) fn max_health(resume: usize, out: usize) -> Vec<u8> {
    let mut code = TEST_RECORD.to_vec();
    let no_record = jump_from(&mut code, EQUAL);
    code.extend_from_slice(&BYTES[VALUES]);
    let no_values = jump_from(&mut code, EQUAL);
    code.extend_from_slice(&BYTES[MAXIMUM]);
    finish(code, &[no_record, no_values], resume, out)
}

/// The stub of `SET_ENTITY_HEALTH`'s guard.
pub(crate) fn health(resume: usize) -> Vec<u8> {
    let mut code = TEST_RECORD.to_vec();
    let no_record = jump_from(&mut code, EQUAL);
    code.extend_from_slice(&HEALTH_BYTES);
    code.extend_from_slice(&jump(resume));
    land(&mut code, no_record);
    code.extend_from_slice(&HEALTH_BYTES[HEALTH_SAVED]);
    code.extend_from_slice(&HEALTH_AFTER[HEALTH_FRAME]);
    code.push(RETURN);
    code
}

pub(crate) const NAME: &str = "ped-max-health-no-record";
pub(crate) const HEALTH_NAME: &str = "ped-health-no-record";

/// Both guards for the title at `base`.
pub(crate) fn ped_health(base: usize) -> Vec<Site> {
    let after = base + HEALTH_AT + HEALTH_BYTES.len();
    vec![
        Site {
            name: NAME,
            at: base + AT,
            expect: BYTES.to_vec(),
            len: BYTES.len().max(JUMP_LEN),
            stub: max_health(base + RESUME, base + OUT),
            context: vec![(base + OUT, OUT_BYTES.to_vec())],
        },
        Site {
            name: HEALTH_NAME,
            at: base + HEALTH_AT,
            expect: HEALTH_BYTES.to_vec(),
            len: HEALTH_BYTES.len().max(JUMP_LEN),
            stub: health(after),
            context: vec![(after, HEALTH_AFTER.to_vec())],
        },
    ]
}

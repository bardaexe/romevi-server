// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/native_guards.rs`. Changed by the ROME VI contributors, 2026: split by what
// the guards protect (an update state machine here), the shared code pieces moved to `code.rs`, and the addresses the
// stubs go on to named here.

//! Guards in one update state machine of the game's: setup can leave a partial allocation, and
//! its record and array are read without a check. Each takes the original failure path, which
//! releases whatever was allocated and resets the state.

use super::code::finish;

pub(super) const SETUP_AT: usize = 0x153_7542;
pub(super) const SETUP_BYTES: [u8; 16] = [
    0xC5, 0xFA, 0x10, 0x8F, 0x6C, 6, 0, 0, 0xC5, 0xFA, 0x10, 0x97, 0x70, 6, 0, 0,
];
pub(super) const RECORD_AT: usize = 0x153_7562;
pub(super) const RECORD_BYTES: [u8; 16] = [
    0x48, 0x8B, 0x87, 0x90, 5, 0, 0, 0x8B, 0x40, 0x20, 0x83, 0xC0, 0xFD, 0x83, 0xF8, 2,
];
pub(super) const ARRAY_AT: usize = 0x153_73FA;
pub(super) const ARRAY_BYTES: [u8; 19] = [
    0x44, 0x8B, 0x44, 0x10, 0x20, 0x41, 0x83, 0xC0, 0xFD, 0x41, 0x83, 0xF8, 2, 0x0F, 0x83, 0xDA, 0,
    0, 0,
];
pub(super) const ARRAY_SCAN_AT: usize = 0x153_744C;
pub(super) const ARRAY_SCAN_BYTES: [u8; 18] = [
    0x48, 0x8B, 0x86, 0x98, 5, 0, 0, 0x01, 0xD1, 0x31, 0xD2, 0xC1, 0xE1, 3, 0x48, 0x8D, 0x0C, 0x89,
];

pub(super) fn setup(resume: usize, failure: usize) -> Vec<u8> {
    let mut code = vec![
        0x48, 0x83, 0xBF, 0x90, 5, 0, 0, 0, 0x74, 0, // cmp [rdi+590h],0; jz failure
        0x48, 0x83, 0xBF, 0x98, 5, 0, 0, 0, 0x74, 0, // cmp [rdi+598h],0; jz failure
    ];
    code.extend_from_slice(&SETUP_BYTES);
    finish(code, &[9, 19], resume, failure)
}

pub(super) fn record(resume: usize, failure: usize) -> Vec<u8> {
    let mut code = RECORD_BYTES[..7].to_vec(); // mov rax,[rdi+590h]
    code.extend_from_slice(&[0x48, 0x85, 0xC0, 0x74, 0]);
    // Replay load, subtract and compare. The original JAE at resume must
    // see the exact comparison flags, not the pointer test's flags.
    code.extend_from_slice(&RECORD_BYTES[7..]);
    finish(code, &[11], resume, failure)
}

pub(super) fn array(resume: usize, failure: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xC0, 0x74, 0]; // test array base
    code.extend_from_slice(&ARRAY_BYTES[..13]); // indexed load, subtract, compare
    code.extend_from_slice(&[0x73, 0]); // original JAE, relocated to failure
    finish(code, &[4, 19], resume, failure)
}

/// The other branch of the same state machine scans the array for status 3.
/// Check it too so recovery cannot merely move the null read to that loop.
pub(super) fn array_scan(resume: usize, failure: usize) -> Vec<u8> {
    let mut code = ARRAY_SCAN_BYTES[..7].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC0, 0x74, 0]);
    code.extend_from_slice(&ARRAY_SCAN_BYTES[7..]);
    finish(code, &[11], resume, failure)
}

/// The update's original failure path: releases whatever was allocated and resets the state
/// ([`SETUP_AT`], [`RECORD_AT`]).
pub(super) const FAILURE: usize = 0x153_75A8;
/// Where the array's readers go when a record is not status 3 or 4 ([`ARRAY_AT`],
/// [`ARRAY_SCAN_AT`]).
pub(super) const ARRAY_FAILURE: usize = 0x153_74E7;

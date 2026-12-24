// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the maximum health's guard (`ped_health.rs`).

//! The guard's stub, run with a health record, with one that has no values, and with none.

use super::kernel;
use super::ped_health::{health, max_health};

/// Memory the stub reads: as many words as the farthest field asks for.
#[repr(C, align(16))]
struct Words([u64; 16]);

/// The record's values, at `+0x20` of the record and `+0x68` of what lies there.
const HOLDER_WORD: usize = 0x20 / 8;
const VALUES_WORD: usize = 0x68 / 8;
/// The answers of the test's two ends.
const SET: u32 = 1;
const NOTHING: u32 = 2;

/// `mov eax, answer; ret`.
fn answer(answer: u32) -> Vec<u8> {
    let mut code = vec![0xB8];
    code.extend_from_slice(&answer.to_le_bytes());
    code.push(0xC3);
    code
}

/// `code` in executable memory of its own, for the test's length.
struct Code(*mut u8);

impl Code {
    fn new(code: &[u8]) -> Self {
        let at = kernel::allocate(code.len(), kernel::EXECUTE_READWRITE);
        assert!(!at.is_null());
        // SAFETY: new memory of our own, as long as the code.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at, code.len()) };
        kernel::flush(at, code.len());
        Self(at)
    }
}

impl Drop for Code {
    fn drop(&mut self) {
        // SAFETY: the test's own memory; nothing runs in it any more.
        unsafe { kernel::free(self.0) };
    }
}

#[test]
fn a_person_without_a_health_record_has_nothing_set() {
    let (set, nothing) = (Code::new(&answer(SET)), Code::new(&answer(NOTHING)));
    // `mov rax,rcx`: the stub finds the record in `rax`.
    let mut code = vec![0x48, 0x89, 0xC8];
    code.extend(max_health(set.0 as usize, nothing.0 as usize));
    let code = Code::new(&code);
    // SAFETY: a leaf that ends in one of the two answers' `ret`.
    let run: extern "system" fn(*const Words) -> u32 = unsafe { std::mem::transmute(code.0) };
    let mut holder = Words([0; 16]);
    let mut record = Words([0; 16]);
    record.0[HOLDER_WORD] = (&raw const holder) as u64;
    assert_eq!(run(&raw const record), NOTHING, "a record without values");
    holder.0[VALUES_WORD] = 1;
    record.0[HOLDER_WORD] = (&raw const holder) as u64;
    assert_eq!(run(&raw const record), SET);
    assert_eq!(run(std::ptr::null()), NOTHING, "no record");
}

/// The function around the health guard's stub: its two pushes and its frame (`push rsi; push rbx;
/// sub rsp,0x38; vmovaps [rsp+0x20],xmm6`), then the record in `rax`.
const HEALTH_ENTRY: [u8; 15] = [
    0x56, 0x53, 0x48, 0x83, 0xEC, 0x38, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x20, 0x48, 0x89, 0xC8,
];
/// What stands for the function after the stub: `mov eax,edx` (what it read), its frame given back.
const HEALTH_END: [u8; 9] = [0x89, 0xD0, 0x48, 0x83, 0xC4, 0x38, 0x5B, 0x5E, 0xC3];

#[test]
fn a_person_without_a_health_record_keeps_the_health_it_has() {
    let end = Code::new(&HEALTH_END);
    let mut code = HEALTH_ENTRY.to_vec();
    code.extend(health(end.0 as usize));
    let code = Code::new(&code);
    // SAFETY: a whole function: its entry, the stub, and one of the two ends, each of which gives the
    // frame back.
    let run: extern "system" fn(*const Words) -> u32 = unsafe { std::mem::transmute(code.0) };
    let mut record = Words([0; 16]);
    record.0[1] = u64::from(SET);
    assert_eq!(run(&raw const record), SET, "the record is read");
    assert_eq!(run(std::ptr::null()), 0, "no record: back at once");
}

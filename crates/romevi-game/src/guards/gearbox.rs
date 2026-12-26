// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`sites.rs`,
// `code.rs`).

//! The gearbox natives: `_GET_NUM_AVAILABLE_VEHICLE_GEARS` (`0x5480F51BCA4DD119`, handler
//! `+0x4A84C90`, worker `+0x4AAEC10`) and `_SET_VEHICLE_MAXIMUM_AND_MINIMUM_GEAR`
//! (`0xAD1695F626AD9EE8`, handler `+0x4A93D90`, worker `+0x4A9CD60`). Each worker finds the
//! vehicle (`+0xD35050`, tested), looks its gearbox up (`mov ecx,[rax+0x9c]; call +0x5056860`,
//! which answers 0 for a handle of another kind than `0x40000` or a slot without one) and reads
//! through the answer unchecked (`mov eax,[rax+0xe4]`; `lea rcx,[rax+0x10]; jmp +0x24E58A0`). A
//! boat, a bicycle or anything else without a gearbox ends the game there.
//!
//! Each worker (one caller each) is replaced whole from its entry by a stub that does the same
//! steps, read from the worker's bytes, with the null test the game leaves out: no gearbox
//! answers 0 gears, or sets nothing. The worker's bytes after the replaced entry must be this
//! build's too, as the stub repeats them.

use super::code::{JUMP_LEN, call, conditional, jump, near_target};
use super::sites::Site;

/// The count's worker, whole.
pub(crate) const COUNT_AT: usize = 0x4AA_EC10;
pub(crate) const COUNT_BYTES: [u8; 67] = [
    0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x49, 0x08, 0x48, 0x89, 0x44, 0x24, 0x28,
    0x48, 0x89, 0x4C, 0x24, 0x30, 0x48, 0x85, 0xC0, 0x74, 0x22, 0x48, 0x8D, 0x4C, 0x24, 0x28, 0xE8,
    0x1C, 0x64, 0x28, 0xFC, 0x48, 0x85, 0xC0, 0x74, 0x13, 0x8B, 0x88, 0x9C, 0x00, 0x00, 0x00, 0xE8,
    0x1C, 0x7C, 0x5A, 0x00, 0x8B, 0x80, 0xE4, 0x00, 0x00, 0x00, 0xEB, 0x02, 0x31, 0xC0, 0x48, 0x83,
    0xC4, 0x38, 0xC3,
];
/// The bytes the count's jump replaces: `sub rsp,0x38; mov rax,[rcx]; mov rcx,[rcx+8];
/// mov [rsp+0x28],rax`.
const COUNT_ENTRY: usize = 16;

/// The setter's worker, whole.
pub(crate) const SET_AT: usize = 0x4A9_CD60;
pub(crate) const SET_BYTES: [u8; 87] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x01, 0x48, 0x8B, 0x49, 0x08, 0x48, 0x89, 0x44,
    0x24, 0x28, 0x48, 0x89, 0x4C, 0x24, 0x30, 0x48, 0x85, 0xC0, 0x74, 0x33, 0x48, 0x8D, 0x4C, 0x24,
    0x28, 0x44, 0x89, 0xC6, 0x89, 0xD7, 0xE8, 0xC5, 0x82, 0x29, 0xFC, 0x48, 0x85, 0xC0, 0x74, 0x1F,
    0x8B, 0x88, 0x9C, 0x00, 0x00, 0x00, 0xE8, 0xC5, 0x9A, 0x5B, 0x00, 0x48, 0x8D, 0x48, 0x10, 0x89,
    0xFA, 0x41, 0x89, 0xF0, 0x48, 0x83, 0xC4, 0x38, 0x5F, 0x5E, 0xE9, 0xF1, 0x8A, 0xA4, 0xFD, 0x90,
    0x48, 0x83, 0xC4, 0x38, 0x5F, 0x5E, 0xC3,
];
/// The bytes the setter's jump replaces: the two pushes and the count's same 16 bytes.
const SET_ENTRY: usize = 18;

/// What both workers call: the vehicle of a script value, its gearbox, and the setter's own
/// worker that the setter's tail jumps to.
pub(crate) const VEHICLE: usize = 0xD3_5050;
pub(crate) const GEARBOX: usize = 0x505_6860;
pub(crate) const GEARS_SET: usize = 0x24E_58A0;

/// `test rax,rax`, and the near `je` after it.
const TEST_RAX: [u8; 3] = [0x48, 0x85, 0xC0];
const EQUAL: u8 = 0x84;

/// The count's steps in [`COUNT_BYTES`]: to the vehicle's test, the argument of the vehicle's
/// lookup, the gearbox's lookup argument, the gear count's read, the worker's end, the "no
/// vehicle" answer (`xor eax,eax` and the end).
mod count {
    use std::ops::Range;
    pub(super) const TO_TEST: Range<usize> = 0x00..0x18;
    pub(super) const VEHICLE_ARGUMENT: Range<usize> = 0x1A..0x1F;
    pub(super) const GEARBOX_ARGUMENT: Range<usize> = 0x29..0x2F;
    pub(super) const GEARS: Range<usize> = 0x34..0x3A;
    pub(super) const END: Range<usize> = 0x3E..0x43;
    pub(super) const NONE: Range<usize> = 0x3C..0x43;
}

/// The setter's steps in [`SET_BYTES`], the same way; `TO_TAIL` ends before its tail jump.
mod set {
    use std::ops::Range;
    pub(super) const TO_TEST: Range<usize> = 0x00..0x1A;
    pub(super) const VEHICLE_ARGUMENT: Range<usize> = 0x1C..0x26;
    pub(super) const GEARBOX_ARGUMENT: Range<usize> = 0x30..0x36;
    pub(super) const TO_TAIL: Range<usize> = 0x3B..0x4A;
    pub(super) const NONE: Range<usize> = 0x50..0x57;
}

/// A null test of `rax`, its `je` to be set: where its displacement is.
fn null_test(code: &mut Vec<u8>) -> usize {
    code.extend_from_slice(&TEST_RAX);
    conditional(code, EQUAL)
}

/// The count's stub: no vehicle or no gearbox answers 0 gears.
pub(crate) fn count(vehicle: usize, gearbox: usize) -> Vec<u8> {
    let mut code = COUNT_BYTES[count::TO_TEST].to_vec();
    let mut none = vec![conditional(&mut code, EQUAL)];
    code.extend_from_slice(&COUNT_BYTES[count::VEHICLE_ARGUMENT]);
    code.extend_from_slice(&call(vehicle));
    none.push(null_test(&mut code));
    code.extend_from_slice(&COUNT_BYTES[count::GEARBOX_ARGUMENT]);
    code.extend_from_slice(&call(gearbox));
    none.push(null_test(&mut code));
    code.extend_from_slice(&COUNT_BYTES[count::GEARS]);
    code.extend_from_slice(&COUNT_BYTES[count::END]);
    land(&mut code, &none);
    code.extend_from_slice(&COUNT_BYTES[count::NONE]);
    code
}

/// The setter's stub: no vehicle or no gearbox sets nothing.
pub(crate) fn set(vehicle: usize, gearbox: usize, gears_set: usize) -> Vec<u8> {
    let mut code = SET_BYTES[set::TO_TEST].to_vec();
    let mut none = vec![conditional(&mut code, EQUAL)];
    code.extend_from_slice(&SET_BYTES[set::VEHICLE_ARGUMENT]);
    code.extend_from_slice(&call(vehicle));
    none.push(null_test(&mut code));
    code.extend_from_slice(&SET_BYTES[set::GEARBOX_ARGUMENT]);
    code.extend_from_slice(&call(gearbox));
    none.push(null_test(&mut code));
    code.extend_from_slice(&SET_BYTES[set::TO_TAIL]);
    code.extend_from_slice(&jump(gears_set));
    land(&mut code, &none);
    code.extend_from_slice(&SET_BYTES[set::NONE]);
    code
}

/// The branches at `from` lead to the end of `code` as it is now.
fn land(code: &mut [u8], from: &[usize]) {
    let here = code.len();
    for &displacement in from {
        near_target(code, displacement, here);
    }
}

pub(crate) const COUNT_NAME: &str = "vehicle-gears-count-no-gearbox";
pub(crate) const SET_NAME: &str = "vehicle-gears-set-no-gearbox";

/// Both gearbox guards for the title at `base`: each replaces its worker's entry and needs the
/// rest of the worker to be this build's.
pub(crate) fn gearbox(base: usize) -> Vec<Site> {
    let guard = |name, at: usize, bytes: &[u8], entry: usize, stub| Site {
        name,
        at: base + at,
        expect: bytes[..entry].to_vec(),
        len: entry.max(JUMP_LEN),
        stub,
        context: vec![(base + at, bytes.to_vec())],
    };
    vec![
        guard(
            COUNT_NAME,
            COUNT_AT,
            &COUNT_BYTES,
            COUNT_ENTRY,
            count(base + VEHICLE, base + GEARBOX),
        ),
        guard(
            SET_NAME,
            SET_AT,
            &SET_BYTES,
            SET_ENTRY,
            set(base + VEHICLE, base + GEARBOX, base + GEARS_SET),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a `call rel32` at `offset` of a worker at `at` goes.
    fn target(at: usize, bytes: &[u8], offset: usize) -> usize {
        let displacement = i32::from_le_bytes(bytes[offset + 1..offset + 5].try_into().unwrap());
        (at as i64 + offset as i64 + 5 + i64::from(displacement)) as usize
    }

    #[test]
    fn the_workers_call_the_lookups_the_stubs_call() {
        assert_eq!(
            target(COUNT_AT, &COUNT_BYTES, count::VEHICLE_ARGUMENT.end),
            VEHICLE
        );
        assert_eq!(
            target(COUNT_AT, &COUNT_BYTES, count::GEARBOX_ARGUMENT.end),
            GEARBOX
        );
        assert_eq!(
            target(SET_AT, &SET_BYTES, set::VEHICLE_ARGUMENT.end),
            VEHICLE
        );
        assert_eq!(
            target(SET_AT, &SET_BYTES, set::GEARBOX_ARGUMENT.end),
            GEARBOX
        );
        assert_eq!(target(SET_AT, &SET_BYTES, set::TO_TAIL.end), GEARS_SET);
    }

    #[test]
    fn the_drivetrain_reads_the_gearbox_the_workers_look_up() {
        let (offset, _) = crate::vehicle_input::sites::GEARBOX_OF;
        assert_eq!(GEARBOX, offset as usize);
        // `mov eax, [rax + GEARS]`: the gear count both read.
        let gears = &COUNT_BYTES[count::GEARS];
        assert_eq!(gears[..2], [0x8B, 0x80]);
        let at = u32::from_le_bytes(gears[2..].try_into().unwrap());
        assert_eq!(at as usize, crate::vehicle_input::drivetrain::field::GEARS);
    }

    #[test]
    fn each_guard_replaces_only_its_workers_entry() {
        for site in gearbox(0x1_4000_0000) {
            assert!(
                site.len >= JUMP_LEN && site.expect.len() == site.len,
                "{}",
                site.name
            );
        }
    }
}

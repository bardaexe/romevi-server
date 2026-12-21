// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit ebc68c72:
// `mods/sixm/src/wasted_screen.rs` (its tests). Changed by the ROME VI contributors, 2026: the
// hook is found again from a reader over memory the test makes up, and the stub is run on
// Windows only.

//! The Wasted screen's hook: its stub's branches, the entry's jump, and the hook told from
//! another one.
use super::*;

/// Where the made-up entry and stub are.
const ENTRY_AT: usize = 0x1_4000_0000;
const STUB_AT: usize = 0x1_3FF0_0000;
const SWITCH_AT: usize = 0x2000_0000;

/// A reader over made-up memory: each piece at its address.
fn memory(pieces: Vec<(usize, Vec<u8>)>) -> impl Fn(usize, &mut [u8]) -> bool {
    move |at: usize, out: &mut [u8]| {
        pieces.iter().any(|(start, bytes)| {
            let Some(offset) = at.checked_sub(*start) else {
                return false;
            };
            let Some(piece) = bytes.get(offset..offset + out.len()) else {
                return false;
            };
            out.copy_from_slice(piece);
            true
        })
    }
}

#[test]
fn the_stub_s_branches_land_on_the_moved_bytes() {
    let code = stub(0x1000, 0x2000);
    let run = code.len() - ENTRY.len() - crate::guards::code::JUMP_LEN;
    assert_eq!(&code[run..run + ENTRY.len()], &ENTRY);
    // jne at 4 (counts from 6), je at 19 (counts from 21).
    assert_eq!(code[4], 0x75);
    assert_eq!(6 + code[5] as usize, run);
    assert_eq!(code[19], 0x74);
    assert_eq!(21 + code[20] as usize, run);
    assert_eq!(&code[2..4], &[PHASE_AT, PHASE_HUD]);
    // The switch it reads, and the jump on into the function.
    assert_eq!(
        &code[SWITCH_IMMEDIATE_AT..SWITCH_IMMEDIATE_AT + 8],
        &0x1000u64.to_le_bytes()
    );
    assert_eq!(
        crate::guards::code::jump_target(&code[run + ENTRY.len()..]),
        Some(0x2000)
    );
}

#[test]
fn the_entry_s_jump_reaches_the_stub_and_no_farther() {
    let bytes = near_jump(ENTRY_AT, STUB_AT).unwrap();
    assert_eq!(bytes.len(), ENTRY.len());
    assert_eq!(&bytes[NEAR_JUMP_LEN..], &[NOP, NOP]);
    assert_eq!(near_jump_target(ENTRY_AT, &bytes), Some(STUB_AT));
    assert_eq!(near_jump_target(ENTRY_AT, &ENTRY), None);
    assert!(near_jump(ENTRY_AT, ENTRY_AT + 0x1_0000_0000).is_none());
    assert!(near_jump(0x1_0000_0000, 0x10).is_none());
}

#[test]
fn our_hook_is_found_again_and_another_is_not_taken_for_it() {
    let jump = near_jump(ENTRY_AT, STUB_AT).unwrap().to_vec();
    let ours_in = memory(vec![
        (ENTRY_AT, jump.clone()),
        (STUB_AT, stub(SWITCH_AT, ENTRY_AT + ENTRY.len())),
        (SWITCH_AT, vec![1]),
    ]);
    assert_eq!(ours(&ours_in, ENTRY_AT), Some(SWITCH_AT));
    // A stub that goes on elsewhere is someone else's.
    let theirs = memory(vec![
        (ENTRY_AT, jump),
        (STUB_AT, stub(SWITCH_AT, ENTRY_AT + 1)),
        (SWITCH_AT, vec![1]),
    ]);
    assert_eq!(ours(&theirs, ENTRY_AT), None);
    // The game's own entry: no hook yet.
    let stock = memory(vec![(ENTRY_AT, ENTRY.to_vec())]);
    assert_eq!(ours(&stock, ENTRY_AT), None);
}

#[test]
fn an_entry_that_is_not_this_build_s_is_left_alone() {
    let other = memory(vec![(
        ENTRY_AT,
        vec![0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x90],
    )]);
    let refused = hook(&other, ENTRY_AT).unwrap_err();
    assert!(refused.contains("not as expected"), "{refused}");
    let unreadable = memory(Vec::new());
    assert!(hook(&unreadable, ENTRY_AT).is_err());
    assert!(!active(), "nothing was put in");
}

/// Runs the stub on a made-up record: the HUD's phase with the switch set returns at once;
/// anything else runs the moved bytes and goes on at `resume` (code that returns 42).
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
fn the_stub_skips_only_the_hud_s_phase_and_only_while_switched() {
    use crate::guards::kernel::{self, EXECUTE_READWRITE};
    // SAFETY: executable memory of our own, run only as the code written into it.
    unsafe {
        let page = kernel::allocate(4096, EXECUTE_READWRITE) as usize;
        assert_ne!(page, 0);
        let (resume, switch) = (page + 0x200, page + 0x300);
        let tail = [0xB8, 42, 0, 0, 0, 0xC3]; // mov eax, 42; ret
        std::ptr::copy_nonoverlapping(tail.as_ptr(), resume as *mut u8, tail.len());
        let code = stub(switch, resume);
        std::ptr::copy_nonoverlapping(code.as_ptr(), page as *mut u8, code.len());
        let call = |phase: u32| -> usize {
            let mut record = [0u64; 8];
            record[1] = 7; // [rcx+8]
            *((record.as_mut_ptr() as *mut u8).add(usize::from(PHASE_AT)) as *mut u32) = phase;
            let function: extern "system" fn(*mut u64) -> usize = std::mem::transmute(page);
            function(record.as_mut_ptr())
        };
        assert_eq!(call(u32::from(PHASE_HUD)), 42, "switch clear: runs");
        set(switch, true);
        assert_eq!(call(u32::from(PHASE_HUD) + 1), 42, "another phase runs");
        assert_eq!(call(u32::from(PHASE_HUD)), 0, "the HUD's phase skipped");
        set(switch, false);
        assert_eq!(call(u32::from(PHASE_HUD)), 42, "drawn again");
        kernel::free(page as *mut u8);
    }
}

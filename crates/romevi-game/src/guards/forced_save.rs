// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`sites.rs`,
// `code.rs`).

//! The game started as a continued one, without a save and without a load.
//!
//! The content manager's start (`+0x1B6B6B0`, the manager in `rsi`) reads the launch kind
//! (`call +0x5946390`, in `eax`) and the save count ([`SAVE_COUNT`]). Only with kind 1 and a save
//! does it set the manager's "continue" byte (`[rsi+0x1B1]`, [`CONTINUE`]) and, through
//! `+0x2AFD480`, the load-on-start byte; the start address it builds then has no `&NEWGAME` and
//! the content starts as continued. Each run's save folder is empty, so every join is a new game
//! today, whose opening mission the story's ending stops.
//!
//! The guard replaces the two tests ([`AT`], 14 bytes, the call's return address `+0x1B6B6F9`
//! before them): with kind 1 it sets the continue byte whatever the save count, and goes on at
//! [`RESUME`] past the load-on-start call, so no load is asked for. On only with the development
//! probe's word `forced-save` until the in-game tests pass.

use super::code::jump;
use super::sites::Site;

/// The two tests: `cmp eax,1; jne +0x1B6B717; cmp dword [SAVE_COUNT],0; jle +0x1B6B717`.
pub(crate) const AT: usize = 0x1B6_B6FB;
pub(crate) const BYTES: [u8; 14] = [
    0x83, 0xF8, 0x01, 0x75, 0x17, 0x83, 0x3D, 0xC9, 0xC0, 0x28, 0x08, 0x00, 0x7E, 0x0E,
];
/// The save count the second test reads (`+0x1B6B700`: displacement `0x0828C0C9` from the end of
/// its seven bytes).
#[cfg(test)]
const SAVE_COUNT: usize = 0x9DF_77D0;
/// What the tests guard: `mov cl,1; mov byte [rsi+0x1B1],1; call +0x2AFD480`.
pub(crate) const SET_AT: usize = 0x1B6_B709;
pub(crate) const SET_BYTES: [u8; 14] = [
    0xB1, 0x01, 0xC6, 0x86, 0xB1, 0x01, 0x00, 0x00, 0x01, 0xE8, 0x69, 0x1D, 0xF9, 0x00,
];
/// Where both ways go on: `mov r8b,[rsi+0x1B1]`, the start address's "new game" flag.
pub(crate) const RESUME: usize = 0x1B6_B717;
pub(crate) const RESUME_BYTES: [u8; 7] = [0x44, 0x8A, 0x86, 0xB1, 0x01, 0x00, 0x00];

/// The launch kind of a continued start.
const CONTINUED: u8 = 1;
/// The manager's continue byte.
pub(crate) const CONTINUE: u32 = 0x1B1;

/// `cmp eax, CONTINUED`.
const COMPARE_KIND: [u8; 3] = [0x83, 0xF8, CONTINUED];
/// `jne` over the next instruction (`rel8`).
const SKIP_SET: u8 = 0x75;
/// `mov byte [rsi + disp32], 1`.
const SET_CONTINUE: [u8; 2] = [0xC6, 0x86];
const ON: u8 = 1;

/// The stub: `cmp eax,1; jne +7; mov byte [rsi+0x1B1],1; jmp resume`.
pub(crate) fn continued(resume: usize) -> Vec<u8> {
    let mut set = SET_CONTINUE.to_vec();
    set.extend_from_slice(&CONTINUE.to_le_bytes());
    set.push(ON);
    let mut code = COMPARE_KIND.to_vec();
    code.extend_from_slice(&[SKIP_SET, set.len() as u8]);
    code.extend_from_slice(&set);
    code.extend_from_slice(&jump(resume));
    code
}

pub(crate) const NAME: &str = "forced-save-continue";

/// The guard for the title at `base`.
pub(crate) fn forced_save(base: usize) -> Site {
    Site {
        name: NAME,
        at: base + AT,
        expect: BYTES.to_vec(),
        len: BYTES.len(),
        stub: continued(base + RESUME),
        context: vec![
            (base + SET_AT, SET_BYTES.to_vec()),
            (base + RESUME, RESUME_BYTES.to_vec()),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tests_read_the_save_count_and_go_on_at_the_resume() {
        let displacement = i32::from_le_bytes(BYTES[7..11].try_into().unwrap());
        // The `cmp dword [rip+d],0` ends at byte 12.
        assert_eq!(
            (AT as i64 + 12 + i64::from(displacement)) as usize,
            SAVE_COUNT
        );
        // Both short branches land on the resume.
        assert_eq!(AT + 5 + usize::from(BYTES[4]), RESUME);
        assert_eq!(AT + 14 + usize::from(BYTES[13]), RESUME);
        assert_eq!(AT + BYTES.len(), SET_AT);
        assert_eq!(SET_AT + SET_BYTES.len(), RESUME);
        // The byte the game sets is the one the stub sets.
        assert_eq!(
            u32::from_le_bytes(SET_BYTES[4..8].try_into().unwrap()),
            CONTINUE
        );
    }

    #[test]
    fn the_stub_sets_the_byte_only_for_a_continued_start() {
        let stub = continued(0x1234);
        assert_eq!(&stub[..3], &[0x83, 0xF8, 0x01]);
        assert_eq!(stub[3], SKIP_SET);
        // The `jne` skips exactly the `mov byte`.
        assert_eq!(
            &stub[5..5 + usize::from(stub[4])],
            &[0xC6, 0x86, 0xB1, 0x01, 0x00, 0x00, 0x01]
        );
        assert_eq!(
            super::super::code::jump_target(&stub[5 + usize::from(stub[4])..]),
            Some(0x1234)
        );
    }
}

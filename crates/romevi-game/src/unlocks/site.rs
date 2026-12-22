// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the game tests an unlock's flags, and the call replaced there.
//!
//! `test(table, id, mask) -> bool` exists twice in the image: at [`FIRST_TEST`], which the
//! script natives and the game's outfit code use, and at [`SECOND_TEST`], which only the game's
//! own code uses. Both call `find(table, id) -> *flags` ([`FINDER`]) and test the byte it gives
//! against the mask; no flags (null) answers no. Only those two calls are replaced: the code
//! that grants an unlock calls the finder itself, the save's writer walks the table, and both
//! see the game's own bytes.
//!
//! Every byte that matters is checked before anything is replaced: both tests' first
//! instructions with the call, and the finder's.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::image::Image;

use super::KindBit;

/// The two copies of the test function.
pub const FIRST_TEST: u64 = 0x93_E920;
pub const SECOND_TEST: u64 = 0x61_32B0;
/// The finder both call.
pub const FINDER: u64 = 0x93_E950;
/// How far into a test its call to the finder is.
const CALL_IN_TEST: u64 = 14;
/// Bytes of the call (`call rel32`).
const CALL: usize = 5;
const TEST_BYTES: usize = CALL_IN_TEST as usize + CALL;

/// `push rbx; sub rsp, 0x20; cmp dword [rcx+4], 0; mov ebx, r8d; je +0x0E; call FINDER`.
const FIRST_TEST_BYTES: [u8; TEST_BYTES] = [
    0x53, 0x48, 0x83, 0xEC, 0x20, 0x83, 0x79, 0x04, 0x00, 0x44, 0x89, 0xC3, 0x74, 0x0E, 0xE8, 0x1D,
    0x00, 0x00, 0x00,
];
/// The same with `jle +0x0E`.
const SECOND_TEST_BYTES: [u8; TEST_BYTES] = [
    0x53, 0x48, 0x83, 0xEC, 0x20, 0x83, 0x79, 0x04, 0x00, 0x44, 0x89, 0xC3, 0x7E, 0x0E, 0xE8, 0x8D,
    0xB6, 0x32, 0x00,
];
/// `push rsi; push rdi; push rbx; sub rsp, 0x20; lea rsi, [rcx+0x28]; mov rbx, rcx; mov edi, edx`.
const FINDER_BYTES: [u8; 16] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8D, 0x71, 0x28, 0x48, 0x89, 0xCB, 0x89, 0xD7,
];
const TESTS: [(u64, [u8; TEST_BYTES]); 2] = [
    (FIRST_TEST, FIRST_TEST_BYTES),
    (SECOND_TEST, SECOND_TEST_BYTES),
];

/// The finder: `(table, id)` -> where the id's flags are, or null.
type Finder = unsafe extern "C" fn(u64, u64) -> *const u8;

static FINDER_AT: AtomicU64 = AtomicU64::new(0);

/// Why the unlocks cannot be answered, or not everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("this game build is not known")]
    NotThisBuild,
    /// The runtime's code, and how many of the two calls were replaced before it.
    #[error("the runtime answered {code} after {replaced} of 2 calls")]
    Runtime { code: i32, replaced: usize },
}

/// What both tests call instead of the finder.
unsafe extern "C" fn find(table: u64, id: u64) -> *const u8 {
    let finder = FINDER_AT.load(Ordering::Acquire);
    // SAFETY: set to the game's finder before a call was replaced; it gets the caller's own
    // arguments.
    let own = unsafe {
        let finder: Finder = std::mem::transmute(finder as usize);
        finder(table, id)
    };
    if own.is_null() {
        return own;
    }
    // The id is `edx`: the upper half of the register is not part of it.
    // SAFETY: the byte the test itself would read next.
    std::panic::catch_unwind(|| unsafe { super::read_at(own, id as u32) }).unwrap_or(own)
}

/// Whether the bytes `read` gives at both tests and at the finder are this build's.
fn known(read: impl Fn(u64, usize) -> Option<Vec<u8>>) -> bool {
    let is = |at: u64, bytes: &[u8]| read(at, bytes.len()).is_some_and(|found| found == bytes);
    TESTS.iter().all(|(test, bytes)| is(*test, bytes)) && is(FINDER, &FINDER_BYTES)
}

/// Replace the finder's call in both tests; `kind_bit` tells an id's kind. Only while the
/// runtime is attaching the framework; once. Nothing is replaced unless every byte is this
/// build's, and nothing is answered until a kind is opened ([`super::set`]).
pub fn install(image: &Image, kind_bit: KindBit) -> Result<(), Refused> {
    let read = |offset: u64, length: usize| {
        let mut bytes = vec![0; length];
        image
            .read_into(image.at(offset), &mut bytes)
            .then_some(bytes)
    };
    if !known(read) {
        return Err(Refused::NotThisBuild);
    }
    super::KIND_BIT.get_or_init(|| kind_bit);
    FINDER_AT.store(image.at(FINDER), Ordering::Release);
    let host = image.host();
    for (replaced, (test, _)) in TESTS.iter().enumerate() {
        // SAFETY: the runtime checks the call at the site goes to the finder; the replacement
        // takes the finder's arguments and gives its pointer, or one to a byte of ours that
        // lives as long as the framework and is only read.
        let code = unsafe {
            (host.replace)(
                image.at(test + CALL_IN_TEST),
                image.at(FINDER),
                find as *const () as u64,
            )
        };
        if code != 0 {
            return Err(Refused::Runtime { code, replaced });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{FIRST, NO_KIND, SECOND, alone};
    use super::super::{clear, set};
    use super::*;

    /// The image's bytes at the three places, one of them changed when `wrong` says which.
    fn bytes_at(wrong: Option<(u64, usize)>) -> impl Fn(u64, usize) -> Option<Vec<u8>> {
        move |at, length| {
            let mut bytes = match at {
                FIRST_TEST => FIRST_TEST_BYTES.to_vec(),
                SECOND_TEST => SECOND_TEST_BYTES.to_vec(),
                FINDER => FINDER_BYTES.to_vec(),
                _ => return None,
            };
            assert_eq!(bytes.len(), length);
            if let Some((_, index)) = wrong.filter(|(place, _)| *place == at) {
                bytes[index] ^= 1;
            }
            Some(bytes)
        }
    }

    #[test]
    fn both_tests_call_the_finder() {
        for (test, bytes) in TESTS {
            let call = &bytes[CALL_IN_TEST as usize..];
            assert_eq!(call[0], 0xE8);
            let rel = i32::from_le_bytes(call[1..].try_into().unwrap());
            let after = test + TEST_BYTES as u64;
            assert_eq!(after.wrapping_add_signed(i64::from(rel)), FINDER);
            assert!(after < crate::image::MIN_IMAGE_SIZE);
        }
    }

    #[test]
    fn one_different_byte_anywhere_is_another_build() {
        assert!(known(bytes_at(None)));
        for (place, length) in [
            (FIRST_TEST, TEST_BYTES),
            (SECOND_TEST, TEST_BYTES),
            (FINDER, FINDER_BYTES.len()),
        ] {
            for index in 0..length {
                assert!(!known(bytes_at(Some((place, index)))), "{place:#x}+{index}");
            }
        }
        assert!(!known(|_, _| None));
    }

    /// The made-up table's flags: `FIRST`, `SECOND` and `NO_KIND` locked, `FIRST` marked new.
    static FLAGS: [u8; 3] = [0x01, 0x00, 0x00];

    unsafe extern "C" fn finder(_table: u64, id: u64) -> *const u8 {
        [FIRST, SECOND, NO_KIND]
            .iter()
            .position(|known| *known == id as u32)
            .map_or(std::ptr::null(), |at| &FLAGS[at])
    }

    #[test]
    fn a_known_id_of_an_open_kind_reads_unlocked_and_no_other() {
        let _alone = alone();
        FINDER_AT.store(finder as *const () as u64, Ordering::Release);
        let flags = |id: u32| {
            // SAFETY: the finder above gives null or a byte of `FLAGS`.
            unsafe { find(0, u64::from(id)).as_ref() }.copied()
        };
        let all = || [FIRST, SECOND, NO_KIND, 5].map(flags);
        assert_eq!(all(), [Some(0x01), Some(0x00), Some(0x00), None]);
        set(1);
        assert_eq!(all(), [Some(0x07), Some(0x00), Some(0x00), None]);
        set(3);
        assert_eq!(all(), [Some(0x07), Some(0x06), Some(0x00), None]);
        // Rubbish in the register's upper half is not the id's.
        let register = 0xFFFF_0000_0000_0000 | u64::from(FIRST);
        // SAFETY: as above.
        assert_eq!(unsafe { *find(0, register) }, 0x07);
        clear();
        assert_eq!(all(), [Some(0x01), Some(0x00), Some(0x00), None]);
    }
}

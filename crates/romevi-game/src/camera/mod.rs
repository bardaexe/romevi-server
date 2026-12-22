// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 97ab4c03:
// `mods/sixm/src/sky_cam.rs` (`READY`, `READY_TESTS`, `tests_ready`, `ready_known`,
// `with_ready` and the test of the ready byte's test). Changed by the ROME VI contributors,
// 2026: read and written through the game image ROME VI attached, and offsets as `u64`.

//! The title's script cameras: what lets a script camera be made and shown in this build.
//!
//! The title makes and shows a script camera (`CREATE_CAMERA`, `RENDER_SCRIPT_CAMS` and the
//! calls that place one) only while the byte at [`READY`] is 1; its code at [`READY_TESTS`]
//! tests it. The title sets it at the end of its own start-up, which the runtime this framework
//! runs under skips, and other systems of the title test it too: so it is set for the length of
//! one camera call at a time ([`with_ready`]) and put back at once, never left set. Only when
//! both tests read as expected ([`ready_known`]): a build that differs gets no script camera.
//!
//! Found and checked in the game by FasterMP (2026-12-14): `CREATE_CAMERA` takes the camera
//! kind's hash and gives a handle (-1 when it could not), `SET_CAM_ROT` is in radians, and
//! `IS_CAM_RENDERING` says false while a script camera shows.

use std::sync::OnceLock;

use crate::image::Image;

/// The ready byte the title's script cameras test (see the module doc).
pub const READY: u64 = 0xAB7_F998;
/// Where the title tests it: `cmp byte ptr [rip+d32], 1` aimed at [`READY`].
pub const READY_TESTS: [u64; 2] = [0x5A7_34C6, 0x5B7_ECDA];
/// The length of that test: `80 3D`, the 32-bit displacement and the 1.
const TEST_LENGTH: usize = 7;
/// The test's first two bytes: `cmp byte ptr [rip+d32], imm8`.
const CMP_BYTE_RIP: [u8; 2] = [0x80, 0x3D];
/// What the test compares the byte with: ready.
const READY_VALUE: u8 = 1;

/// Whether `code`, read at `at` in the title, is its test of the ready byte: `80 3D d32 01`,
/// with `d32` aimed at [`READY`] (relative to the next instruction).
pub fn tests_ready(code: &[u8], at: u64) -> bool {
    let [first, second, a, b, c, d, value] = *code else {
        return false;
    };
    if [first, second] != CMP_BYTE_RIP || value != READY_VALUE {
        return false;
    }
    let displacement = i64::from(i32::from_le_bytes([a, b, c, d]));
    (at as i64 + TEST_LENGTH as i64).checked_add(displacement) == Some(READY as i64)
}

/// Whether the ready byte is where this build keeps it: the title's own tests of it read as
/// expected, and it is writable. Found once.
pub fn ready_known(image: &Image) -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        crate::memory::writable(image.at(READY))
            && READY_TESTS.iter().all(|&at| {
                image
                    .read::<TEST_LENGTH>(image.at(at))
                    .is_some_and(|code| tests_ready(&code, at))
            })
    })
}

/// Run `call` (a camera native) with the ready byte set, then put back what it was; none,
/// without running it, when the byte isn't known ([`ready_known`]).
///
/// # Safety
/// On the game's main thread, where the natives run, inside the framework's script scope.
pub unsafe fn with_ready<T>(image: &Image, call: impl FnOnce() -> T) -> Option<T> {
    if !ready_known(image) {
        return None;
    }
    let at = image.at(READY);
    let [was] = image.read::<1>(at)?;
    // SAFETY: a byte of the title's writable data, checked writable and read just above; the
    // game's main thread is the one that tests it.
    unsafe { std::ptr::write_volatile(at as *mut u8, READY_VALUE) };
    let out = call();
    // SAFETY: as above.
    unsafe { std::ptr::write_volatile(at as *mut u8, was) };
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_title_s_own_test_of_the_ready_byte_passes() {
        let test = |at: u64| {
            let displacement = (READY as i64 - (at as i64 + TEST_LENGTH as i64)) as i32;
            let [a, b, c, d] = displacement.to_le_bytes();
            [0x80, 0x3D, a, b, c, d, 1]
        };
        for at in READY_TESTS {
            assert!(tests_ready(&test(at), at));
        }
        let at = READY_TESTS[0];
        let mut other = test(at);
        other[6] = 0;
        assert!(!tests_ready(&other, at), "a test for another value");
        assert!(!tests_ready(&test(at), at + 1), "aimed elsewhere");
        assert!(!tests_ready(&test(at)[..6], at), "cut short");
    }
}

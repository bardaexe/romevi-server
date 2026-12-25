// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`place.rs`,
// `patch.rs`).

//! A guard that changes where one of the title's calls goes instead of jumping over its code:
//! the five bytes of `call rel32` are written again to call a stub of our own, placed near the
//! image so the call reaches it. Nothing after the call changes, so a thread inside the called
//! function when the guard goes in returns to the code it left. The stub checks what the
//! function would read and jumps on to it, or answers without it.
//!
//! The call must be this build's (its opcode and its target); a call that goes to a copy of the
//! stub already is from an earlier load of the framework and left as it is.

use super::patch::Refused;
use super::place::{self, NOT_EXPECTED, NOT_READABLE, Outcome};

/// `call rel32`'s opcode, and the bytes of the whole instruction.
pub(crate) const CALL_NEAR: u8 = 0xE8;
pub(crate) const CALL_LEN: usize = 5;
/// How far below the image the stubs are placed at most: the title's calls lie within its first
/// few hundred megabytes, so a call reaches anything this far below it.
pub(crate) const STUB_REACH: usize = 0x4000_0000;

/// `call rel32` at `at` to `target`; none when it is out of a near call's reach.
pub(crate) fn near_call(at: usize, target: usize) -> Option<[u8; CALL_LEN]> {
    let relative = i32::try_from(target as i64 - (at + CALL_LEN) as i64).ok()?;
    let mut bytes = [CALL_NEAR; CALL_LEN];
    bytes[1..].copy_from_slice(&relative.to_le_bytes());
    Some(bytes)
}

/// Where the `call rel32` in `bytes`, at `at`, goes; none when it is no such call.
pub(crate) fn call_target(at: usize, bytes: &[u8]) -> Option<usize> {
    if bytes.len() < CALL_LEN || bytes[0] != CALL_NEAR {
        return None;
    }
    let relative = i32::from_le_bytes(bytes[1..CALL_LEN].try_into().expect("four bytes"));
    Some(((at + CALL_LEN) as i64 + i64::from(relative)) as usize)
}

/// What a call to guard is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// This build's call to its own target.
    Original,
    /// A call to a copy of the stub: the guard is in from an earlier load.
    Guarded,
    /// Neither: left as it is.
    Refused(Refused),
}

/// What the call at `at` is: to `target` as this build has it, or to a copy of `stub`.
pub(crate) fn found(read: super::patch::Read<'_>, at: usize, target: usize, stub: &[u8]) -> Found {
    let now = place::code(read, at, CALL_LEN);
    let Some(goes_to) = call_target(at, &now) else {
        return Found::Refused(if now.is_empty() {
            NOT_READABLE
        } else {
            NOT_EXPECTED
        });
    };
    if goes_to == target {
        Found::Original
    } else if place::code(read, goes_to, stub.len()) == stub {
        Found::Guarded
    } else {
        Found::Refused(NOT_EXPECTED)
    }
}

/// The call at `at` (this build's, [`Found::Original`]) made to call `stub_at` instead.
pub(crate) fn redirect(read: super::patch::Read<'_>, at: usize, stub_at: usize) -> Outcome {
    let now = place::code(read, at, CALL_LEN);
    if now.is_empty() {
        return Outcome::Skipped(NOT_READABLE);
    }
    let Some(over) = near_call(at, stub_at) else {
        return Outcome::Skipped("the stub is out of the call's reach");
    };
    // SAFETY: five bytes of the title's code, one `call rel32` checked by the caller and
    // rechecked with every other thread stopped; the new call leads to a stub that checks and
    // then runs the function the call went to, and returns to the same place.
    match unsafe { super::patch::replace(at as *mut u8, &now, &over, read) } {
        Ok(()) => Outcome::In,
        Err(why) => Outcome::Skipped(why),
    }
}

/// `code` on new memory of its own below `near` (within [`STUB_REACH`]), made executable and
/// never written again or freed once a call may lead there.
pub(crate) fn place_near(code: &[u8], near: usize) -> Result<usize, Refused> {
    os::place_near(code, near, STUB_REACH)
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use super::Refused;
    use crate::guards::kernel::{self, EXECUTE_READ, READWRITE};

    pub(super) fn place_near(code: &[u8], near: usize, reach: usize) -> Result<usize, Refused> {
        let at = kernel::allocate_below(near, reach, code.len(), READWRITE);
        if at.is_null() {
            return Err("no memory for the guard near the game");
        }
        // SAFETY: new memory of our own, large enough for the code, made read and execute
        // before any call may lead to it; freed only while none can have.
        unsafe {
            std::ptr::copy_nonoverlapping(code.as_ptr(), at, code.len());
            if !kernel::protect(at, code.len(), EXECUTE_READ) {
                kernel::free(at);
                return Err("the stub could not be protected");
            }
        }
        kernel::flush(at, code.len());
        Ok(at as usize)
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    use super::Refused;

    pub(super) fn place_near(_code: &[u8], _near: usize, _reach: usize) -> Result<usize, Refused> {
        Err("guards need Windows on x86-64")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_near_call_counts_from_its_end_and_is_read_back() {
        assert_eq!(near_call(0x100, 0x105), Some([CALL_NEAR, 0, 0, 0, 0]));
        let back = near_call(0x100, 0x104).unwrap();
        assert_eq!(back, [CALL_NEAR, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(call_target(0x100, &back), Some(0x104));
        let far = 0x1_4000_0000;
        let call = near_call(far, far - STUB_REACH).unwrap();
        assert_eq!(call_target(far, &call), Some(far - STUB_REACH));
    }

    #[test]
    fn what_is_not_a_near_call_or_out_of_reach_is_none() {
        assert_eq!(near_call(0, 0x1_0000_0000), None);
        assert_eq!(call_target(0, &[0xE9, 0, 0, 0, 0]), None);
        assert_eq!(call_target(0, &[CALL_NEAR, 0, 0]), None);
    }

    #[test]
    fn a_call_is_found_original_guarded_or_refused() {
        let stub = [0x31, 0xC0, 0xC3];
        let code = [&near_call(0x1000, 0x2000).unwrap()[..], &stub].concat();
        // The code as memory at 0x1000; the stub's copy right after the call.
        let read = |at: usize, out: &mut [u8]| {
            let Some(start) = at.checked_sub(0x1000) else {
                return false;
            };
            let Some(bytes) = code.get(start..start + out.len()) else {
                return false;
            };
            out.copy_from_slice(bytes);
            true
        };
        assert_eq!(found(&read, 0x1000, 0x2000, &stub), Found::Original);
        let guarded = [&near_call(0x1000, 0x1005).unwrap()[..], &stub].concat();
        let read_guarded = |at: usize, out: &mut [u8]| {
            let start = at - 0x1000;
            out.copy_from_slice(&guarded[start..start + out.len()]);
            true
        };
        assert_eq!(found(&read_guarded, 0x1000, 0x2000, &stub), Found::Guarded);
        assert_eq!(
            found(&read, 0x1000, 0x3000, &stub),
            Found::Refused(NOT_EXPECTED)
        );
        assert_eq!(
            found(&read, 0x9000, 0x2000, &stub),
            Found::Refused(NOT_READABLE)
        );
    }
}

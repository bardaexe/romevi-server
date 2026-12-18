// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/crashfix.rs` (`install`, `code`, `leads_to`, `patch`). Changed by the ROME VI
// contributors, 2026: the code is read with the reader the caller gives, the result is a value
// the framework logs rather than a line, and the crash report's naming of stubs is left out.

//! Putting a guard in: its stub on memory of its own, then a jump to it over the title's code.
//!
//! The patch jumps to a stub in memory of its own, so it stays good after the framework is
//! reloaded; it is made only over the exact bytes it expects. The stub is never freed once it
//! may have been published.

use super::code::{ABSOLUTE_JUMP, JUMP_LEN, jump, jump_target};
use super::patch::{Read, Refused};

/// What came of putting one guard in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The guard is in now.
    In,
    /// This guard is there already, from an earlier load of the framework. Left as it is.
    AlreadyIn,
    /// Not put in, and why: [`NOT_EXPECTED`] when the bytes differ from this build's.
    Skipped(Refused),
}

/// The code at the site is not the bytes this build has there.
pub const NOT_EXPECTED: Refused = "the code is not as expected";
/// The code at the site, or around it, cannot be read.
pub const NOT_READABLE: Refused = "the code can't be read";
/// A jump that is not this guard's is at the site: another hook. Left as it is.
pub const ANOTHER_HOOK: Refused = "another hook is in there";

impl std::fmt::Display for Outcome {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::In => out.write_str("the guard is in"),
            Self::AlreadyIn => out.write_str("in from before a reload"),
            Self::Skipped(why) => write!(out, "{why}; no guard"),
        }
    }
}

/// The `len` bytes at `at`, or none if they can't all be read: the title was known by a few of
/// its functions, and another mapping may stop short.
pub(crate) fn code(read: Read<'_>, at: usize, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    if read(at, &mut bytes) {
        bytes
    } else {
        Vec::new()
    }
}

/// Whether `at` holds nothing but our own jump to a copy of `stub`, which runs the replaced
/// instructions itself: for whoever checks a function's first bytes before calling it. Compared
/// with what is there and not with what this run put there, as the guard may be an earlier
/// load's.
pub(crate) fn leads_to(read: Read<'_>, at: usize, stub: &[u8]) -> bool {
    let head = code(read, at, JUMP_LEN);
    let Some(to) = jump_target(&head) else {
        return false;
    };
    code(read, to, stub.len()) == stub
}

/// Puts a jump to `stub` over the `len` bytes at `at`, which start `expect`.
pub(crate) fn install(
    read: Read<'_>,
    at: usize,
    expect: &[u8],
    len: usize,
    stub: &[u8],
) -> Outcome {
    let now = code(read, at, len);
    if now.is_empty() {
        return Outcome::Skipped(NOT_READABLE);
    }
    if now[..2] == ABSOLUTE_JUMP[..2] {
        return if leads_to(read, at, stub) {
            Outcome::AlreadyIn
        } else {
            Outcome::Skipped(ANOTHER_HOOK)
        };
    }
    if now[..expect.len()] != *expect {
        return Outcome::Skipped(NOT_EXPECTED);
    }
    let mut over = vec![NOP; len];
    let placed = match os::stub(stub) {
        Ok(placed) => placed,
        Err(why) => return Outcome::Skipped(why),
    };
    over[..JUMP_LEN].copy_from_slice(&jump(placed));
    // From here on the allocation lives for the process, even on error: it may have been
    // published before a final protection or cache failure.
    // SAFETY: `len` bytes of the title's code, checked above, rechecked with every other thread
    // stopped; the jump leads to a stub that runs what it replaces.
    match unsafe { super::patch::replace(at as *mut u8, &now, &over, read) } {
        Ok(()) => Outcome::In,
        Err(why) => Outcome::Skipped(why),
    }
}

/// `nop`: what fills the bytes replaced after the jump.
const NOP: u8 = 0x90;

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use super::Refused;
    use crate::guards::kernel::{self, EXECUTE_READ, READWRITE};

    /// `stub` on new memory of its own, made executable and never written again. Freed only
    /// when nothing can have run it yet.
    pub(super) fn stub(stub: &[u8]) -> Result<usize, Refused> {
        let at = kernel::allocate(stub.len(), READWRITE);
        if at.is_null() {
            return Err("no memory for the guard");
        }
        // SAFETY: new memory of our own, large enough for the stub, made read and execute
        // before anyone may jump to it; freed only while nobody can have.
        unsafe {
            std::ptr::copy_nonoverlapping(stub.as_ptr(), at, stub.len());
            if !kernel::protect(at, stub.len(), EXECUTE_READ) {
                kernel::free(at);
                return Err("the stub could not be protected");
            }
        }
        kernel::flush(at, stub.len());
        Ok(at as usize)
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    use super::Refused;

    pub(super) fn stub(_stub: &[u8]) -> Result<usize, Refused> {
        Err("guards need Windows on x86-64")
    }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::super::kernel::{self, EXECUTE_READWRITE, VirtualAlloc};
    use super::super::patch::tests::read_own;
    use super::*;

    const RESERVE: u32 = 0x2000;
    const COMMIT: u32 = 0x1000;
    const NO_ACCESS: u32 = 0x01;
    const READWRITE: u32 = 0x04;

    #[test]
    fn a_site_that_cannot_be_read_gets_no_guard() {
        // Two pages kept, one of them there: a mapping that stops short.
        // SAFETY: new memory of our own.
        let page = unsafe {
            let at = VirtualAlloc(std::ptr::null_mut(), 0x2000, RESERVE, NO_ACCESS);
            assert!(!at.is_null() && !VirtualAlloc(at, 0x1000, COMMIT, READWRITE).is_null());
            at as usize
        };
        assert_eq!(code(&read_own, page, 16), [0; 16]);
        assert!(
            code(&read_own, page + 0x1000 - 8, 16).is_empty(),
            "the end of it isn't there"
        );
        let refused = Outcome::Skipped(NOT_READABLE);
        assert_eq!(
            install(&read_own, page + 0x1000 - 8, &[0; 16], 16, &[0xC3]),
            refused
        );
        assert_eq!(
            install(&read_own, page + 0x1800, &[0; 16], 16, &[0xC3]),
            refused
        );
        assert_eq!(
            install(&read_own, page, &[1; 16], 16, &[0xC3]),
            Outcome::Skipped(NOT_EXPECTED)
        );
        // SAFETY: what was reserved above.
        unsafe { kernel::free(page as *mut u8) };
    }

    #[test]
    fn our_own_guard_is_told_from_another_jump() {
        let stub = super::super::world::nothing(&super::super::vehicle::CONTROL_BYTES, 0x1234_5678);
        let other =
            super::super::world::nothing(&super::super::vehicle::CONTROL_BYTES, 0x1234_5679);
        let guarded = |to: &[u8]| jump(to.as_ptr() as usize);
        assert!(leads_to(&read_own, guarded(&stub).as_ptr() as usize, &stub));
        assert!(!leads_to(
            &read_own,
            guarded(&other).as_ptr() as usize,
            &stub
        ));
        assert!(!leads_to(&read_own, jump(8).as_ptr() as usize, &stub));
        assert!(!leads_to(&read_own, stub.as_ptr() as usize, &stub));
    }

    #[test]
    fn a_guard_goes_in_once_and_runs_its_stub() {
        let mut function = vec![0xB8, 1, 0, 0, 0, 0xC3];
        function.resize(JUMP_LEN + 2, 0xCC);
        // SAFETY: executable memory of our own, run only as the code written into it.
        unsafe {
            let at = kernel::allocate(4096, EXECUTE_READWRITE);
            assert!(!at.is_null());
            std::ptr::copy_nonoverlapping(function.as_ptr(), at, function.len());
            let f: extern "system" fn() -> u32 = std::mem::transmute(at);
            assert_eq!(f(), 1);
            let stub = [0xB8, 7, 0, 0, 0, 0xC3]; // mov eax,7; ret
            let site = at as usize;
            assert_eq!(
                install(&read_own, site, &function[..6], JUMP_LEN, &stub),
                Outcome::In
            );
            assert_eq!(f(), 7);
            assert!(leads_to(&read_own, site, &stub));
            let again = install(&read_own, site, &function[..6], JUMP_LEN, &stub);
            assert_eq!(again, Outcome::AlreadyIn);
            let other = [0xB8, 8, 0, 0, 0, 0xC3];
            assert_eq!(
                install(&read_own, site, &function[..6], JUMP_LEN, &other),
                Outcome::Skipped(ANOTHER_HOOK),
                "another stub's jump is not this guard"
            );
            kernel::free(at);
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported patching (`patch.rs`).

//! When the framework's patches may be placed, and how: while the title has not started
//! ([`at_start`]: no thread runs its code, so its bytes are simply written), or in the running game
//! ([`in_the_running_game`]: a join from single player). There every write goes through
//! [`super::patch::replace`]: every other thread stopped, none of them inside the bytes or on its
//! way back into them. At any other time nothing is placed.

use std::sync::atomic::{AtomicU8, Ordering};

use super::patch::{self, Refused};

/// Nothing may be placed now.
const CLOSED: u8 = 0;
/// The title has not started.
const AT_START: u8 = 1;
/// The game runs.
const RUNNING: u8 = 2;

static WHEN: AtomicU8 = AtomicU8::new(CLOSED);

/// Closes again however the placing ends.
struct Close;

impl Drop for Close {
    fn drop(&mut self) {
        WHEN.store(CLOSED, Ordering::Release);
    }
}

fn during<R>(when: u8, place: impl FnOnce() -> R) -> R {
    WHEN.store(when, Ordering::Release);
    let _close = Close;
    place()
}

/// Run `place` with patches allowed, before the title's first instruction.
pub fn at_start<R>(place: impl FnOnce() -> R) -> R {
    during(AT_START, place)
}

/// Run `place` with patches allowed while the game runs. From a thread of the framework's own that
/// holds no lock the game's threads may wait for.
pub fn in_the_running_game<R>(place: impl FnOnce() -> R) -> R {
    during(RUNNING, place)
}

/// Whether patches may be placed now.
pub fn may_place() -> bool {
    WHEN.load(Ordering::Acquire) != CLOSED
}

/// Whether the title's threads run while patches are placed.
pub fn game_runs() -> bool {
    WHEN.load(Ordering::Acquire) == RUNNING
}

/// Write `bytes` over the code at `at` while the game runs, with every other thread stopped.
///
/// # Safety
/// `at..at + bytes.len()` is mapped code the caller has checked, and `bytes` leaves code there that
/// every thread may run.
pub unsafe fn write(at: usize, bytes: &[u8]) -> Result<(), Refused> {
    // SAFETY: the caller's mapped code.
    let now = unsafe { std::slice::from_raw_parts(at as *const u8, bytes.len()) }.to_vec();
    let read = |from: usize, out: &mut [u8]| {
        // SAFETY: only pieces of the caller's mapped code are read again; nothing is allocated.
        unsafe { std::ptr::copy_nonoverlapping(from as *const u8, out.as_mut_ptr(), out.len()) };
        true
    };
    // SAFETY: the caller's promise; the bytes are compared once more with every thread stopped.
    unsafe { patch::replace(at as *mut u8, &now, bytes, &read) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_are_placed_only_inside_one_of_the_two_and_closed_after_a_panic_too() {
        assert!(!may_place() && !game_runs());
        at_start(|| assert!(may_place() && !game_runs()));
        in_the_running_game(|| assert!(may_place() && game_runs()));
        let failed = std::panic::catch_unwind(|| in_the_running_game(|| panic!("a part failed")));
        assert!(failed.is_err());
        assert!(!may_place() && !game_runs());
    }
}

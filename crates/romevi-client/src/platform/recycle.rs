// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A switch to another server asks for a fresh framework script thread (`crate::frame::switch`):
//! the frame driver (`crate::attach`) ends the old one after the frame and starts a new one at
//! the next, so what the game ties to the old thread goes with it.
//!
//! The game may also end the thread itself (when it ends its scripts, such as when the world is
//! loaded again in the same run). The frame driver then starts another, and what the old thread
//! held as its own (the copies made mission entities) is no longer the framework's. The new
//! owner is noticed here ([`owner_seen`]), and each feature that marks what it made its own
//! keeps an [`Ownership`]: once the owner changed so, it forgets its marks and makes its copies
//! the new thread's own again.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// A fresh script thread was asked for and not made yet.
static ASKED: AtomicBool = AtomicBool::new(false);

/// The framework script threads, as the frame driver starts and ends them.
static OWNERS: Owners = Owners::new();

/// Ask for a fresh framework script thread after this frame.
pub(crate) fn ask() {
    ASKED.store(true, Ordering::Release);
}

/// Whether a fresh thread was asked for; the ask is taken.
pub(crate) fn take() -> bool {
    ASKED.swap(false, Ordering::AcqRel)
}

/// The framework's script thread `id` started. True when it replaces one the framework did not
/// end itself (the game ended it): the features' [`Ownership`]s are renewed.
pub(crate) fn owner_seen(id: u32) -> bool {
    OWNERS.seen(id)
}

/// The framework ended its own script thread (a switch, or the player's own story going on):
/// the next one started is not a replacement.
pub(crate) fn owner_ended() {
    OWNERS.ended();
}

/// The script thread ids the framework ran in, and how many were replaced without the
/// framework ending the one before.
struct Owners {
    /// The id of the thread last started; [`NO_OWNER`] before the first and once the framework
    /// ended it itself.
    last: AtomicU32,
    /// How many threads replaced one the game ended.
    replaced: AtomicU32,
}

/// No framework script thread to compare with (the game's thread ids start above it).
const NO_OWNER: u32 = 0;

impl Owners {
    const fn new() -> Self {
        Self {
            last: AtomicU32::new(NO_OWNER),
            replaced: AtomicU32::new(0),
        }
    }

    fn seen(&self, id: u32) -> bool {
        let before = self.last.swap(id, Ordering::AcqRel);
        let replaced = before != NO_OWNER && before != id;
        if replaced {
            self.replaced.fetch_add(1, Ordering::AcqRel);
        }
        replaced
    }

    fn ended(&self) {
        self.last.store(NO_OWNER, Ordering::Release);
    }

    fn replaced(&self) -> u32 {
        self.replaced.load(Ordering::Acquire)
    }
}

/// A feature's marks of what it made the framework's own, under which script thread: kept in
/// the feature's state and asked once a frame.
#[derive(Debug, Default)]
pub(crate) struct Ownership {
    /// How many threads had been replaced when the marks were last good.
    replaced: u32,
}

impl Ownership {
    pub(crate) const fn new() -> Self {
        Self { replaced: 0 }
    }

    /// True once after the game ended the framework's script thread and another started: the
    /// feature forgets its marks, so its copies are made the new thread's own.
    pub(crate) fn renewed(&mut self) -> bool {
        self.renewed_at(OWNERS.replaced())
    }

    fn renewed_at(&mut self, replaced: u32) -> bool {
        let renewed = self.replaced != replaced;
        self.replaced = replaced;
        renewed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_the_game_ended_is_reported_replaced_exactly_once() {
        let owners = Owners::new();
        assert!(!owners.seen(7), "the first thread replaces none");
        assert!(!owners.seen(7), "the same thread again is no change");
        assert!(owners.seen(9));
        assert!(!owners.seen(9));
        assert_eq!(owners.replaced(), 1);
    }

    #[test]
    fn a_thread_the_framework_ended_itself_is_not_a_replacement() {
        let owners = Owners::new();
        owners.seen(7);
        owners.ended();
        assert!(!owners.seen(9));
        assert_eq!(owners.replaced(), 0);
    }

    #[test]
    fn an_ownership_is_renewed_once_per_replacement() {
        let owners = Owners::new();
        let mut ownership = Ownership::new();
        owners.seen(7);
        assert!(!ownership.renewed_at(owners.replaced()));
        owners.seen(9);
        assert!(ownership.renewed_at(owners.replaced()));
        assert!(!ownership.renewed_at(owners.replaced()));
    }
}

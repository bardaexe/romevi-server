// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game locks behind story progress, answered as unlocked while the server says so.
//!
//! The game keeps one table of unlocks ([`table`]): an id, the hash of an item's name, with a
//! byte of flags. Every "is it unlocked" the game or its scripts ask goes through two copies of
//! one small test, which finds the id's byte and tests it. The finder's call in both is
//! replaced ([`site`]): for an id whose kind the server opened, the test reads a byte of ours,
//! the game's own with "unlocked" and "visible" set; for any other, the game's own byte.
//!
//! Nothing is ever written to the game's table, so nothing has to be given back and no save can
//! carry an unlock: the moment a kind is off again ([`set`], [`clear`]), the next question is
//! answered by the game's byte. An id the table does not have stays unknown. A single id may have a
//! rule of its own ([`rules`]), which counts before its kind.
//!
//! Which kind an id is comes from outside (a function given to [`site::install`]): kinds are
//! bits of a set here.

pub mod asked;
pub mod rules;
pub mod site;
pub mod table;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// The table's flags the game tests for "unlocked" (`UNLOCK_IS_UNLOCKED`, `+0x15003BD`) and
/// "visible" (`UNLOCK_IS_VISIBLE`, `+0x44D253D`).
pub const UNLOCKED: u8 = 0x02;
pub const VISIBLE: u8 = 0x04;

/// The bit of an id's kind in a set of kinds; 0 for an id of no kind.
pub type KindBit = fn(u32) -> u32;

/// The kinds open now, as a set of bits.
static OPEN: AtomicU32 = AtomicU32::new(0);
/// How an id's kind is found; settled at attach.
static KIND_BIT: OnceLock<KindBit> = OnceLock::new();

/// Every flags byte by its value: what the test reads in place of the game's own.
static BYTES: [u8; 256] = {
    let mut bytes = [0; 256];
    let mut value = 0;
    while value < bytes.len() {
        bytes[value] = value as u8;
        value += 1;
    }
    bytes
};

/// Open exactly the kinds of `kinds`.
pub fn set(kinds: u32) {
    OPEN.store(kinds, Ordering::Release);
}

/// Open nothing: the game's own locks count again.
pub fn clear() {
    set(0);
}

/// The kinds open now.
pub fn open() -> u32 {
    OPEN.load(Ordering::Acquire)
}

/// The flags the test reads for an id whose own flags are `flags`: with "unlocked" and
/// "visible" when it is open, else the game's.
pub fn answer(flags: u8, open: bool) -> u8 {
    if open {
        flags | UNLOCKED | VISIBLE
    } else {
        flags
    }
}

/// Whether `id` is open: a rule for it says so, or without one its kind is.
pub fn is_open(id: u32) -> bool {
    if let Some(open) = rules::of(id) {
        return open;
    }
    let kinds = open();
    if kinds == 0 {
        return false;
    }
    let bit = KIND_BIT.get().map_or(0, |kind_bit| kind_bit(id));
    if bit == 0 {
        asked::note(id);
    }
    kinds & bit != 0
}

/// Where the test reads the flags of `id`, which the game keeps at `own`: `own` itself, or a
/// byte of ours for an open id. The game only reads it.
///
/// # Safety
/// `own` points to a readable byte.
unsafe fn read_at(own: *const u8, id: u32) -> *const u8 {
    if !is_open(id) {
        return own;
    }
    // SAFETY: the caller's; volatile because the game's other threads may write it.
    let flags = unsafe { own.read_volatile() };
    &BYTES[usize::from(answer(flags, true))]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    /// An id of kind bit 1, one of kind bit 2 and one of no kind.
    pub(crate) const FIRST: u32 = 0xF238_661C;
    pub(crate) const SECOND: u32 = 0xC3A0_87DC;
    pub(crate) const NO_KIND: u32 = 0x35FB_EA7B;

    fn kind_bit(id: u32) -> u32 {
        match id {
            FIRST => 1,
            SECOND => 2,
            _ => 0,
        }
    }

    /// The tests that change what is open, one at a time, starting with nothing open.
    pub(crate) fn alone() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        let guard = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        KIND_BIT.get_or_init(|| kind_bit);
        clear();
        rules::replace(Vec::new());
        rules::in_force(false);
        guard
    }

    #[test]
    fn an_open_id_gains_unlocked_and_visible_and_keeps_the_rest() {
        for flags in 0..=u8::MAX {
            assert_eq!(answer(flags, false), flags);
            let open = answer(flags, true);
            assert_eq!(open & (UNLOCKED | VISIBLE), UNLOCKED | VISIBLE);
            assert_eq!(open & !(UNLOCKED | VISIBLE), flags & !(UNLOCKED | VISIBLE));
            assert_eq!(BYTES[usize::from(flags)], flags);
        }
    }

    #[test]
    fn only_the_open_kinds_are_answered() {
        let _alone = alone();
        assert!(![FIRST, SECOND, NO_KIND].into_iter().any(is_open));
        set(1);
        assert!(is_open(FIRST) && !is_open(SECOND) && !is_open(NO_KIND));
        set(u32::MAX);
        assert!(is_open(FIRST) && is_open(SECOND) && !is_open(NO_KIND));
        clear();
        assert!(!is_open(FIRST));
    }

    #[test]
    fn the_game_s_byte_is_read_but_never_written() {
        let _alone = alone();
        let own = 0x81u8;
        // SAFETY: `own` is a readable byte.
        let read = |id| unsafe { read_at(&raw const own, id) };
        assert_eq!(read(FIRST), &raw const own);
        set(1);
        // SAFETY: a byte of ours.
        assert_eq!(unsafe { *read(FIRST) }, 0x87);
        assert_eq!(read(SECOND), &raw const own);
        assert_eq!(own, 0x81);
        clear();
        assert_eq!(read(FIRST), &raw const own);
    }
}

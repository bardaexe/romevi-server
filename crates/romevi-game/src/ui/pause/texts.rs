// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/native_settings.rs` (text entries of our own, answered for
// hashes of our own). Changed by the ROME VI contributors, 2026: the entries are of the game's own
// plain kind, the words live in fixed buffers that are used in turn and never freed, and the
// range of hashes is one the game's table was asked about first.

//! Words of ours in the game's text lookup: a range of hashes no text of the game has, and for
//! each a plain text entry whose words are ours. No label of the game is touched.
//!
//! A widget keeps the address of its words for as long as it lives. So words are never written
//! over at once: each text has [`BUFFERS`] places used in turn, an address stays good for ever,
//! and what is there is always a finished text of an earlier or a later turn.

use std::ffi::CStr;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};

use super::code::{EVERY_TABLE, PLAIN_TEXT_CLASS, TEXT_LOCK};
use crate::image::Image;

/// The places a text's words are written to, in turn.
pub const BUFFERS: usize = 4;
/// The bytes of a place, the end mark among them.
pub const BUFFER_BYTES: usize = 208;
/// The bytes of words a text takes.
pub const MOST_WORDS: usize = BUFFER_BYTES - 1;

/// Where our range of hashes may start, in the order they are tried. Any numbers do: a range is
/// taken only when the game has no text in it.
const BASES: [u32; 6] = [
    0x524F_4D00,
    0x5245_5600,
    0x6D65_7600,
    0x7061_7500,
    0x9A3C_5100,
    0xC71E_2B00,
];

/// The game's text lookup.
pub type FindText = unsafe extern "C" fn(*mut u64, u32, u8, *mut u64) -> usize;

/// A plain text entry as the game has them.
#[repr(C)]
struct Entry {
    /// Its virtual table: the game's own for plain texts.
    class: AtomicUsize,
    words: AtomicUsize,
}

struct Text {
    entry: Entry,
    turn: AtomicUsize,
    buffers: [[AtomicU8; BUFFER_BYTES]; BUFFERS],
}

/// `COUNT` texts of ours. Always a `static`: the game keeps addresses into it.
pub struct Texts<const COUNT: usize> {
    /// The first hash; 0 until a range was found.
    base: AtomicU32,
    texts: [Text; COUNT],
}

impl<const COUNT: usize> Default for Texts<COUNT> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const COUNT: usize> Texts<COUNT> {
    pub const fn new() -> Self {
        Self {
            base: AtomicU32::new(0),
            texts: [const {
                Text {
                    entry: Entry {
                        class: AtomicUsize::new(0),
                        words: AtomicUsize::new(0),
                    },
                    turn: AtomicUsize::new(0),
                    buffers: [const { [const { AtomicU8::new(0) }; BUFFER_BYTES] }; BUFFERS],
                }
            }; COUNT],
        }
    }

    /// Whether a range was found: until then none of our texts has a hash.
    pub fn ready(&self) -> bool {
        self.base.load(Ordering::Acquire) != 0
    }

    /// Take the range starting at `base`, with the game's image at `image`.
    pub(super) fn start(&'static self, base: u32, image: u64) {
        for text in &self.texts {
            text.entry
                .class
                .store((image + PLAIN_TEXT_CLASS) as usize, Ordering::Relaxed);
            let words = text.buffers[0].as_ptr() as usize;
            text.entry.words.store(words, Ordering::Relaxed);
        }
        self.base.store(base, Ordering::Release);
    }

    /// The hash of text `index`; 0 (no text) until a range was found, or for one we do not have.
    pub fn hash(&self, index: usize) -> u32 {
        match self.base.load(Ordering::Acquire) {
            0 => 0,
            base if index < COUNT => base + index as u32,
            _ => 0,
        }
    }

    /// Which text of ours `hash` is.
    pub fn index(&self, hash: u32) -> Option<usize> {
        let base = self.base.load(Ordering::Acquire);
        let index = hash.checked_sub(base)? as usize;
        (base != 0 && index < COUNT).then_some(index)
    }

    /// The entry the lookup answers for `hash`, when it is ours.
    pub fn entry(&self, hash: u32) -> Option<usize> {
        self.index(hash)
            .map(|index| std::ptr::from_ref(&self.texts[index].entry) as usize)
    }

    /// Give text `index` other words, in its next place. One caller at a time (the framework's
    /// tick).
    pub fn set(&'static self, index: usize, words: &CStr) {
        let Some(text) = self.texts.get(index) else {
            return;
        };
        let turn = (text.turn.load(Ordering::Relaxed) + 1) % BUFFERS;
        let buffer = &text.buffers[turn];
        let bytes = words.to_bytes();
        let kept = bytes.len().min(MOST_WORDS);
        // The last byte is never anything but the end mark, whatever is being written.
        for (index, place) in buffer[..MOST_WORDS].iter().enumerate() {
            let byte = if index < kept { bytes[index] } else { 0 };
            place.store(byte, Ordering::Relaxed);
        }
        text.turn.store(turn, Ordering::Relaxed);
        text.entry
            .words
            .store(buffer.as_ptr() as usize, Ordering::Release);
    }

    /// The words text `index` has now.
    #[cfg(test)]
    fn words(&self, index: usize) -> String {
        let text = &self.texts[index];
        let bytes: Vec<u8> = text.buffers[text.turn.load(Ordering::Relaxed)]
            .iter()
            .map(|byte| byte.load(Ordering::Relaxed))
            .take_while(|&byte| byte != 0)
            .collect();
        String::from_utf8(bytes).unwrap()
    }

    /// Find our range: the first that has no text of the game in it, asked through `find` (the
    /// game's own lookup). False when every range is taken or the lookup faulted.
    ///
    /// # Safety
    /// On the framework's script thread, inside its scope; `find` runs the game's lookup, whose
    /// bytes were checked.
    pub unsafe fn find_range(&'static self, image: &Image, find: FindText) -> bool {
        let mut base = None;
        let mut body = || {
            base = free_base(&BASES, COUNT as u32, |hash| {
                let mut table = EVERY_TABLE;
                // SAFETY: the game's lookup, under its lock, asked as its own callers ask.
                unsafe { find(&mut table, hash, 1, std::ptr::null_mut()) != 0 }
            });
        };
        // SAFETY: the caller's promise; the lock is the one the lookup's callers take.
        let ran = unsafe {
            crate::ui::guarded(
                image,
                "looking for free text hashes",
                image.at(TEXT_LOCK),
                &mut body,
            )
        };
        if let (true, Some(base)) = (ran, base) {
            self.start(base, image.at(0));
        }
        self.ready()
    }
}

/// The first of `bases` with none of its `count` hashes `taken`.
fn free_base(bases: &[u32], count: u32, mut taken: impl FnMut(u32) -> bool) -> Option<u32> {
    bases
        .iter()
        .copied()
        .find(|base| (0..count).all(|index| !taken(base + index)))
}

/// Whether a table handle names a table (the game's own test, +0x53E9EA0).
fn names_a_table(handle: u64) -> bool {
    const NO_INDEX: u32 = u32::MAX;
    handle as u32 != 0 && (handle >> 32) as u32 != NO_INDEX
}

/// Tell the lookup's caller which table a text of ours is in: "every table", which the game
/// counts no use of. A table the caller still holds is left to it.
///
/// # Safety
/// `table` and `found` are what the game handed its lookup: null, or a handle it may write.
pub unsafe fn answer_tables(table: *mut u64, found: *mut u64) {
    // SAFETY: the caller's promise.
    unsafe {
        if !table.is_null() {
            *table = EVERY_TABLE;
        }
        if !found.is_null() && !names_a_table(*found) {
            *found = EVERY_TABLE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_with_a_text_of_the_game_in_it_is_passed_over() {
        assert_eq!(free_base(&[100, 200], 10, |_| false), Some(100));
        assert_eq!(free_base(&[100, 200], 10, |hash| hash == 109), Some(200));
        assert_eq!(free_base(&[100, 200], 10, |hash| hash == 110), Some(100));
        assert_eq!(free_base(&[100, 200], 10, |_| true), None);
    }

    #[test]
    fn no_text_has_a_hash_before_the_range_is_found() {
        static TEXTS: Texts<4> = Texts::new();
        assert_eq!(
            (TEXTS.hash(0), TEXTS.index(0), TEXTS.entry(0)),
            (0, None, None)
        );
        TEXTS.start(100, 0x1_4000_0000);
        assert_eq!((TEXTS.hash(0), TEXTS.hash(3), TEXTS.hash(4)), (100, 103, 0));
        assert_eq!((TEXTS.index(103), TEXTS.index(104)), (Some(3), None));
        assert_eq!((TEXTS.index(99), TEXTS.entry(99)), (None, None));
        assert!(TEXTS.entry(100).is_some());
    }

    #[test]
    fn words_change_in_the_next_place_and_the_ones_before_stay() {
        static TEXTS: Texts<1> = Texts::new();
        TEXTS.start(100, 0x1_4000_0000);
        let address = || TEXTS.texts[0].entry.words.load(Ordering::Relaxed);
        TEXTS.set(0, c"one");
        let first = address();
        for words in [c"two", c"three", c"four"] {
            TEXTS.set(0, words);
            assert_ne!(address(), first);
        }
        assert_eq!(TEXTS.words(0), "four");
        // SAFETY: a buffer of the static above, which always ends.
        let kept = unsafe { CStr::from_ptr(first as *const std::ffi::c_char) };
        assert_eq!(kept, c"one", "three changes later");
        TEXTS.set(0, c"five");
        assert_eq!(address(), first, "the places are used in turn");
    }

    #[test]
    fn long_words_are_cut_and_always_end() {
        static TEXTS: Texts<1> = Texts::new();
        let long = std::ffi::CString::new("a".repeat(MOST_WORDS + 50)).unwrap();
        TEXTS.set(0, &long);
        assert_eq!(TEXTS.words(0).len(), MOST_WORDS);
        TEXTS.set(5, &long); // no such text: nothing happens
    }

    #[test]
    fn a_table_the_caller_holds_is_not_written_over() {
        let (mut table, mut found) = (0u64, 0x0000_0005_1234_5678u64);
        // SAFETY: two numbers of ours.
        unsafe { answer_tables(&mut table, &mut found) };
        assert_eq!((table, found), (EVERY_TABLE, 0x0000_0005_1234_5678));
        for mut nothing in [0u64, 0xFFFF_FFFF_1234_5678] {
            // SAFETY: as above; null is allowed.
            unsafe { answer_tables(std::ptr::null_mut(), &mut nothing) };
            assert_eq!(nothing, EVERY_TABLE);
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The replay window: which frame counters of one direction were already taken.

/// Counters remembered behind the highest one; an older frame is refused.
pub const WINDOW: u64 = 1024;
/// Bits in one word of the window.
const WORD_BITS: u64 = u64::BITS as u64;
/// Words holding the window.
const WORDS: usize = (WINDOW / WORD_BITS) as usize;

/// A sliding window of [`WINDOW`] counters (RFC 6479's idea, as a ring of bits). Counters start
/// at 1; 0 is never taken.
#[derive(Clone, Debug)]
pub struct Window {
    highest: u64,
    seen: [u64; WORDS],
}

impl Default for Window {
    fn default() -> Self {
        Self::new()
    }
}

impl Window {
    pub fn new() -> Self {
        Self {
            highest: 0,
            seen: [0; WORDS],
        }
    }

    /// The highest counter taken so far (0 before the first).
    pub fn highest(&self) -> u64 {
        self.highest
    }

    /// Takes a counter: true the first time it is seen within the window, false for a repeat,
    /// for one older than the window, and for 0.
    pub fn take(&mut self, counter: u64) -> bool {
        if counter == 0 {
            return false;
        }
        if counter > self.highest {
            self.advance(counter);
        } else if self.highest - counter >= WINDOW {
            return false;
        }
        let (word, bit) = Self::place(counter);
        if self.seen[word] & bit != 0 {
            return false;
        }
        self.seen[word] |= bit;
        true
    }

    /// Moves the window's front to `counter`, forgetting the counters it leaves behind.
    fn advance(&mut self, counter: u64) {
        if counter - self.highest >= WINDOW {
            self.seen = [0; WORDS];
        } else {
            for passed in self.highest + 1..=counter {
                let (word, bit) = Self::place(passed);
                self.seen[word] &= !bit;
            }
        }
        self.highest = counter;
    }

    fn place(counter: u64) -> (usize, u64) {
        let slot = counter % WINDOW;
        ((slot / WORD_BITS) as usize, 1 << (slot % WORD_BITS))
    }
}

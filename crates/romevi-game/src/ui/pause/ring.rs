// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A fixed ring of records of numbers, written by the hooks on whatever thread the game runs them
//! and read by the framework's tick. Writing takes no lock and allocates nothing. When the tick
//! falls a whole ring behind, the oldest records are lost, and counted.

use std::sync::atomic::{AtomicU64, Ordering, fence};

/// The numbers in a record.
pub const WORDS: usize = 12;
/// One record.
pub type Record = [u64; WORDS];

/// A record's place: `turn` is the number of the record it holds plus one, 0 while it is written.
struct Slot {
    turn: AtomicU64,
    words: [AtomicU64; WORDS],
}

pub struct Ring<const SLOTS: usize> {
    /// Records written so far.
    written: AtomicU64,
    /// Records read so far. Only the reader changes it.
    read: AtomicU64,
    slots: [Slot; SLOTS],
}

impl<const SLOTS: usize> Default for Ring<SLOTS> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const SLOTS: usize> Ring<SLOTS> {
    pub const fn new() -> Self {
        Self {
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
            slots: [const {
                Slot {
                    turn: AtomicU64::new(0),
                    words: [const { AtomicU64::new(0) }; WORDS],
                }
            }; SLOTS],
        }
    }

    /// Add a record. From any thread.
    pub fn push(&self, record: Record) {
        let number = self.written.fetch_add(1, Ordering::Relaxed);
        let slot = &self.slots[(number % SLOTS as u64) as usize];
        slot.turn.store(0, Ordering::Relaxed);
        fence(Ordering::Release);
        for (word, value) in slot.words.iter().zip(record) {
            word.store(value, Ordering::Relaxed);
        }
        slot.turn.store(number + 1, Ordering::Release);
    }

    /// Hand every record since the last call to `take`, oldest first; how many were lost. One
    /// caller at a time (the framework's tick).
    pub fn drain(&self, mut take: impl FnMut(Record)) -> u64 {
        let written = self.written.load(Ordering::Acquire);
        let mut number = self.read.load(Ordering::Relaxed);
        let oldest = written.saturating_sub(SLOTS as u64);
        let mut lost = oldest.saturating_sub(number);
        number = number.max(oldest);
        while number < written {
            let slot = &self.slots[(number % SLOTS as u64) as usize];
            let turn = slot.turn.load(Ordering::Acquire);
            if turn <= number {
                // Still being written: it is read at the next call.
                break;
            }
            let record = std::array::from_fn(|index| slot.words[index].load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if turn == number + 1 && slot.turn.load(Ordering::Relaxed) == turn {
                take(record);
            } else {
                lost += 1;
            }
            number += 1;
        }
        self.read.store(number, Ordering::Relaxed);
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(value: u64) -> Record {
        [value; WORDS]
    }

    fn drained<const SLOTS: usize>(ring: &Ring<SLOTS>) -> (Vec<u64>, u64) {
        let mut out = Vec::new();
        let lost = ring.drain(|record| out.push(record[0]));
        (out, lost)
    }

    #[test]
    fn records_come_out_once_in_order() {
        let ring = Ring::<4>::new();
        assert_eq!(drained(&ring), (vec![], 0));
        ring.push(record(1));
        ring.push(record(2));
        assert_eq!(drained(&ring), (vec![1, 2], 0));
        ring.push(record(3));
        assert_eq!(drained(&ring), (vec![3], 0));
        assert_eq!(drained(&ring), (vec![], 0));
    }

    #[test]
    fn a_reader_left_behind_is_told_what_it_lost() {
        let ring = Ring::<4>::new();
        for value in 0..10 {
            ring.push(record(value));
        }
        assert_eq!(drained(&ring), (vec![6, 7, 8, 9], 6));
    }

    #[test]
    fn a_record_being_written_is_left_for_later() {
        let ring = Ring::<4>::new();
        ring.push(record(1));
        ring.push(record(2));
        ring.slots[1].turn.store(0, Ordering::Relaxed);
        assert_eq!(drained(&ring), (vec![1], 0));
        ring.slots[1].turn.store(2, Ordering::Relaxed);
        assert_eq!(drained(&ring), (vec![2], 0));
    }

    #[test]
    fn many_writers_lose_nothing_that_fits() {
        static RING: Ring<4096> = Ring::new();
        std::thread::scope(|scope| {
            for writer in 0..4u64 {
                scope.spawn(move || (0..1000).for_each(|n| RING.push(record(writer * 1000 + n))));
            }
        });
        let (mut out, lost) = drained(&RING);
        out.sort_unstable();
        assert_eq!((out, lost), ((0..4000).collect(), 0));
    }
}

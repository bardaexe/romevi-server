// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server tells the anti-cheat, on its way there. The server never waits for it: a
//! full feed loses its oldest records, and counts them. While nothing reads it, nothing is kept.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};

use romevi_guard_api::Observation;

/// The most the feed holds, in bytes.
pub(crate) const ROOM: usize = 4 * 1024 * 1024;
/// What a record takes beside its body: its own fields and its place in the queue.
const RECORD: usize = std::mem::size_of::<Observation>();

/// The feed: many threads put records in, the thread that writes to the anti-cheat takes them.
#[derive(Default)]
pub(crate) struct Feed {
    /// Someone reads it.
    open: AtomicBool,
    queue: Mutex<Queue>,
    ready: Condvar,
    taken: AtomicU64,
    dropped: AtomicU64,
}

#[derive(Default)]
struct Queue {
    records: VecDeque<Observation>,
    bytes: usize,
}

/// The records counted since the server started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) taken: u64,
    /// Of those, the ones lost because the feed was full.
    pub(crate) dropped: u64,
}

impl Feed {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether anything put in is kept: ask before making a record that costs something.
    pub(crate) fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    /// Someone reads from now on, from an empty feed.
    pub(crate) fn open(&self) {
        *self.queue() = Queue::default();
        self.open.store(true, Ordering::Release);
    }

    /// Nobody reads any more: what is left goes, and [`Feed::next`] ends.
    pub(crate) fn close(&self) {
        let mut queue = self.queue();
        self.open.store(false, Ordering::Release);
        *queue = Queue::default();
        drop(queue);
        self.ready.notify_all();
    }

    pub(crate) fn put(&self, record: Observation) {
        if !self.is_open() {
            return;
        }
        self.taken.fetch_add(1, Ordering::Relaxed);
        let mut queue = self.queue();
        queue.bytes += RECORD + record.body.len();
        queue.records.push_back(record);
        while queue.bytes > ROOM
            && let Some(oldest) = queue.records.pop_front()
        {
            queue.bytes -= RECORD + oldest.body.len();
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        drop(queue);
        self.ready.notify_one();
    }

    /// Everything waiting, once there is something; none once the feed is closed.
    pub(crate) fn next(&self) -> Option<VecDeque<Observation>> {
        let mut queue = self.queue();
        loop {
            if !self.is_open() {
                return None;
            }
            if !queue.records.is_empty() {
                queue.bytes = 0;
                return Some(std::mem::take(&mut queue.records));
            }
            queue = self.ready.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub(crate) fn counts(&self) -> Counts {
        Counts {
            taken: self.taken.load(Ordering::Relaxed),
            dropped: self.dropped.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: u16, size: usize) -> Observation {
        Observation {
            kind,
            at: 0,
            player: 0,
            body: vec![0; size],
        }
    }

    #[test]
    fn a_feed_nobody_reads_keeps_nothing() {
        let feed = Feed::default();
        feed.put(record(1, 1));
        assert_eq!(feed.counts(), Counts::default());
        feed.open();
        feed.put(record(2, 1));
        assert_eq!(feed.next().unwrap(), [record(2, 1)]);
        feed.close();
        assert!(feed.next().is_none());
    }

    #[test]
    fn a_reader_that_stalls_loses_the_oldest_records_and_they_are_counted() {
        const SIZE: usize = ROOM / 4 - RECORD;
        let feed = Feed::default();
        feed.open();
        for kind in 0..6 {
            feed.put(record(kind, SIZE));
        }
        let kinds: Vec<u16> = feed.next().unwrap().iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [2, 3, 4, 5]);
        assert_eq!(
            feed.counts(),
            Counts {
                taken: 6,
                dropped: 2
            }
        );
        // The room is free again.
        feed.put(record(9, SIZE));
        assert_eq!(feed.next().unwrap().len(), 1);
        assert_eq!(feed.counts().dropped, 2);
    }
}

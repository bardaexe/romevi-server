// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A lane: the connections waiting to be served by one thread, and their timers. The socket's
//! thread has one of its own; a server's threads ([`super::lanes`]) have one each.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Condvar},
    time::Instant,
};

#[cfg(feature = "server")]
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use bytes::Bytes;

use crate::meter::Meter;

use super::order::{Ordered, Rank};
use super::state::{Shared, Slot};

/// When a connection's timer is due, by time and then by the connection's id.
type Timers = BTreeMap<(Instant, u64), Arc<Slot>>;

/// What one thread serves.
pub(super) struct Lane {
    /// The connections that are wanted, the longest first.
    pub(super) waiting: Ordered<VecDeque<Arc<Slot>>>,
    /// Waited for with the queue's lock, by a lane's thread.
    pub(super) ready: Condvar,
    /// The timers of the connections it served last.
    timers: Ordered<Timers>,
    pub(super) work: Meter,
    /// The longest a packet waited for it lately, in nanoseconds.
    #[cfg(feature = "server")]
    longest_wait: AtomicU64,
}

impl Default for Lane {
    fn default() -> Self {
        Self {
            waiting: Ordered::new(Rank::Small, VecDeque::new()),
            ready: Condvar::new(),
            timers: Ordered::new(Rank::Small, Timers::new()),
            work: Meter::default(),
            #[cfg(feature = "server")]
            longest_wait: AtomicU64::new(0),
        }
    }
}

impl Lane {
    /// The next connection to serve.
    pub(super) fn next(&self) -> Option<Arc<Slot>> {
        self.waiting.lock().pop_front()
    }

    /// A packet waited this long for it.
    #[cfg(feature = "server")]
    pub(super) fn waited(&self, wait: Option<Duration>) {
        let nanos = wait.map_or(0, |wait| wait.as_nanos());
        let nanos = u64::try_from(nanos).unwrap_or(u64::MAX);
        self.longest_wait.fetch_max(nanos, Ordering::Relaxed);
    }

    #[cfg(feature = "server")]
    pub(super) fn longest_wait(&self) -> Duration {
        Duration::from_nanos(self.longest_wait.load(Ordering::Relaxed))
    }

    /// The longest wait counts anew.
    #[cfg(feature = "server")]
    pub(super) fn forget_waits(&self) {
        self.longest_wait.store(0, Ordering::Relaxed);
    }

    /// When its next timer is due.
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.timers.lock().first_key_value().map(|((at, _), _)| *at)
    }

    /// Keeps the timer of `slot`, due at `at`.
    pub(super) fn set_timer(&self, at: Instant, slot: &Arc<Slot>) {
        self.timers.lock().insert((at, slot.id), Arc::clone(slot));
    }

    /// Forgets the timer of `slot` that was due at `at`.
    pub(super) fn drop_timer(&self, at: Instant, slot: &Slot) {
        self.timers.lock().remove(&(at, slot.id));
    }

    /// A connection whose timer is due at `now`, its timer taken out.
    fn due(&self, now: Instant) -> Option<Arc<Slot>> {
        let mut timers = self.timers.lock();
        let ((at, _), _) = timers.first_key_value()?;
        if *at > now {
            return None;
        }
        timers.pop_first().map(|(_, slot)| slot)
    }
}

impl Shared {
    /// The lane `lane`, or the socket's thread's own (none).
    pub(super) fn lane(&self, lane: Option<usize>) -> &Lane {
        #[cfg(feature = "server")]
        if let Some(index) = lane
            && let Some(lane) = self.lanes.get().and_then(|lanes| lanes.lane(index))
        {
            return lane;
        }
        #[cfg(not(feature = "server"))]
        let _ = lane;
        &self.own
    }

    /// The lane that serves `slot` next: none for the socket's thread.
    pub(super) fn lane_of(&self, slot: &Slot) -> Option<usize> {
        #[cfg(feature = "server")]
        if slot.came_in && self.lanes.get().is_some() {
            return Some(slot.lane.load(std::sync::atomic::Ordering::Acquire));
        }
        #[cfg(not(feature = "server"))]
        let _ = slot;
        None
    }

    /// There is something for `slot`: it is served soon, whoever says so and from whatever
    /// thread. What there is was put there before.
    pub(super) fn want(&self, slot: &Arc<Slot>) {
        if slot.turn.wanted() && !self.queue(slot) {
            self.wake();
        }
    }

    /// [`Shared::want`] on the socket's thread, which looks at its own queue anyway.
    pub(super) fn want_here(&self, slot: &Arc<Slot>) {
        if slot.turn.wanted() {
            self.queue(slot);
        }
    }

    /// The thread serving `slot` is done with it: it goes back into a queue, behind the others,
    /// when there is `more`.
    pub(super) fn served(&self, slot: &Arc<Slot>, more: bool) {
        if slot.turn.finish(more) && !self.queue(slot) {
            self.wake();
        }
    }

    /// Queues `slot` and wakes its lane. False when that is the socket's thread, which is not
    /// woken here.
    fn queue(&self, slot: &Arc<Slot>) -> bool {
        let index = self.lane_of(slot);
        let lane = self.lane(index);
        lane.waiting.lock().push_back(Arc::clone(slot));
        if index.is_some() {
            lane.ready.notify_one();
        }
        index.is_some()
    }

    /// Everyone of `lane` whose timer is due at `now` is wanted.
    pub(super) fn fire(&self, lane: &Lane, now: Instant) {
        while let Some(slot) = lane.due(now) {
            slot.time();
            self.want_here(&slot);
        }
    }
}

/// The datagrams of one connection that wait for its lane's handler.
#[derive(Debug, Default)]
pub(super) struct Received {
    /// Each with when its packet was read.
    waiting: VecDeque<(Instant, Bytes)>,
    /// Their bytes together.
    bytes: usize,
}

impl Received {
    /// Keeps a datagram that came at `at`. Past `most` bytes the oldest are dropped: what a
    /// game said longest ago matters least.
    pub(super) fn keep(&mut self, at: Instant, datagram: Bytes, most: usize) {
        self.bytes += datagram.len();
        self.waiting.push_back((at, datagram));
        while self.bytes > most && self.take().is_some() {}
    }

    pub(super) fn take(&mut self) -> Option<(Instant, Bytes)> {
        let (at, datagram) = self.waiting.pop_front()?;
        self.bytes -= datagram.len();
        Some((at, datagram))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn past_the_most_the_oldest_datagrams_are_dropped() {
        let mut received = Received::default();
        let now = Instant::now();
        for number in 0..100u8 {
            received.keep(now, Bytes::copy_from_slice(&[number; 4]), 40);
        }
        assert_eq!((received.waiting.len(), received.bytes), (10, 40));
        let (_, first) = received.take().unwrap();
        assert_eq!(first[..], [90; 4]);
        assert_eq!(received.bytes, 36);
        // One alone past the most is dropped too, and the count stays right.
        received.keep(now, Bytes::from(vec![0; 41]), 40);
        assert!(received.is_empty());
        assert_eq!(received.bytes, 0);
    }
}

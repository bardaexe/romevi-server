// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the games' syncs have cost the server, and how busy its threads are.
use romevi_quic::Meter;
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

/// What the games' syncs have cost the server since it started: how many, the time spent
/// answering them, the part of it under the world's lock (which one sync at a time holds), and
/// their bytes each way.
#[derive(Default)]
pub(crate) struct Load {
    pub(crate) syncs: AtomicU64,
    pub(crate) nanos: AtomicU64,
    pub(crate) held: AtomicU64,
    pub(crate) received: AtomicU64,
    pub(crate) sent: AtomicU64,
    /// The syncs answered, for how many a second it is now.
    pub(crate) answered: Meter,
    /// The working time of the thread that answers the games' datagrams.
    pub(crate) answers: Meter,
    /// The working time of the resources' thread.
    pub(crate) scripts: Meter,
    /// The time spent on the games' requests, on every stream's thread together.
    pub(crate) requests: Meter,
}

impl Load {
    pub(crate) fn count(&self, started: Instant, received: usize, sent: usize) {
        let now = Instant::now();
        let nanos = u64::try_from((now - started).as_nanos()).unwrap_or(u64::MAX);
        self.answered.add(1, now);
        self.syncs.fetch_add(1, Ordering::Relaxed);
        self.nanos.fetch_add(nanos, Ordering::Relaxed);
        self.received.fetch_add(received as u64, Ordering::Relaxed);
        self.sent.fetch_add(sent as u64, Ordering::Relaxed);
    }

    /// A sync held the world's lock from `since` until now.
    pub(crate) fn held(&self, since: Instant) {
        let nanos = u64::try_from(since.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.held.fetch_add(nanos, Ordering::Relaxed);
    }

    /// Syncs, nanoseconds answering them, nanoseconds of it under the world's lock, bytes
    /// received, bytes sent.
    pub(crate) fn read(&self) -> [u64; 5] {
        [
            &self.syncs,
            &self.nanos,
            &self.held,
            &self.received,
            &self.sent,
        ]
        .map(|n| n.load(Ordering::Relaxed))
    }
}

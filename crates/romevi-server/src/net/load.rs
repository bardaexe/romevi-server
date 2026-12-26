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
    /// The views sent, for how many a second it is now.
    pub(crate) answered: Meter,
    /// The syncs that were taken without a view of their own: a newer one waited beside them.
    pub(crate) superseded: AtomicU64,
    /// The working time of the resources' thread.
    pub(crate) scripts: Meter,
    /// The time spent on the games' requests, on every stream's thread together.
    pub(crate) requests: Meter,
}

impl Load {
    /// `syncs` were answered together since `started`; they carried `received` bytes and their
    /// views `sent`.
    pub(crate) fn count(&self, started: Instant, (received, sent): (usize, usize), syncs: usize) {
        let nanos = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.syncs.fetch_add(syncs as u64, Ordering::Relaxed);
        self.nanos.fetch_add(nanos, Ordering::Relaxed);
        self.received.fetch_add(received as u64, Ordering::Relaxed);
        self.sent.fetch_add(sent as u64, Ordering::Relaxed);
    }

    /// `sent` views went out, and `superseded` syncs were taken without one.
    pub(crate) fn views(&self, sent: u64, superseded: u64) {
        self.answered.add(sent, Instant::now());
        self.superseded.fetch_add(superseded, Ordering::Relaxed);
    }

    /// Syncs held the world's lock from `since` until now.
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

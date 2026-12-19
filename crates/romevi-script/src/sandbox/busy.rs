// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How long a sandbox's scripts have run in all: every run of one of its threads, a run that
//! starts inside another run of the same sandbox counted once, with the run around it.

use std::{
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

/// The time a sandbox's scripts have run, and how many of its runs are under way.
#[derive(Default)]
pub(crate) struct Busy {
    /// The time counted so far, in nanoseconds.
    nanos: AtomicU64,
    /// The runs under way: only the outermost is timed.
    depth: AtomicUsize,
}

impl Busy {
    /// `run`, timed unless another run of this sandbox is already being timed.
    pub(crate) fn time<T>(&self, run: impl FnOnce() -> T) -> T {
        let started = self.enter().then(Instant::now);
        let result = run();
        self.leave(started.map(|started| started.elapsed()));
        result
    }

    /// A run starts: true when it is the outermost one.
    fn enter(&self) -> bool {
        self.depth.fetch_add(1, Ordering::Relaxed) == 0
    }

    /// A run ends; `took` is the outermost run's time, none for one inside it.
    fn leave(&self, took: Option<Duration>) {
        self.depth.fetch_sub(1, Ordering::Relaxed);
        if let Some(took) = took {
            let nanos = u64::try_from(took.as_nanos()).unwrap_or(u64::MAX);
            let _ = self
                .nanos
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |total| {
                    Some(total.saturating_add(nanos))
                });
        }
    }

    /// The time counted so far.
    pub(crate) fn total(&self) -> Duration {
        Duration::from_nanos(self.nanos.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_inside_another_is_counted_once_with_it() {
        let busy = Busy::default();
        assert!(busy.enter());
        assert!(!busy.enter());
        busy.leave(None);
        busy.leave(Some(Duration::from_millis(5)));
        assert_eq!(busy.total(), Duration::from_millis(5));
        assert!(
            busy.enter(),
            "after the outer run ends, the next is outermost again"
        );
        busy.leave(Some(Duration::from_millis(2)));
        assert_eq!(busy.total(), Duration::from_millis(7));
    }
}

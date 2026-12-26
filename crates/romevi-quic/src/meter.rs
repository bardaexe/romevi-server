// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How much of something happens a second, counted by the threads that do it and read by
//! anyone: a thread's working time, or answers given. Lock-free, and the time is an argument.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

/// How long a meter counts before it says a new figure.
pub const METER_WINDOW: Duration = Duration::from_secs(1);

const NANOS_PER_SECOND: f64 = 1e9;

/// An amount counted as it happens, and how much of it there was a second lately. A thread's
/// working time is counted in nanoseconds ([`Meter::worked`]).
#[derive(Debug)]
pub struct Meter {
    /// What the times below count from.
    origin: Instant,
    total: AtomicU64,
    /// The window being counted: when it began (nanoseconds after `origin`) and its amount.
    began: AtomicU64,
    counting: AtomicU64,
    /// The amount a second of the last whole window.
    last: AtomicU64,
    /// When something was last counted (nanoseconds after `origin`).
    newest: AtomicU64,
}

impl Default for Meter {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl Meter {
    /// A meter that starts counting at `now`.
    pub fn new(now: Instant) -> Self {
        Self {
            origin: now,
            total: AtomicU64::new(0),
            began: AtomicU64::new(0),
            counting: AtomicU64::new(0),
            last: AtomicU64::new(0),
            newest: AtomicU64::new(0),
        }
    }

    /// Counts `amount` at `now`.
    pub fn add(&self, amount: u64, now: Instant) {
        self.total.fetch_add(amount, Ordering::Relaxed);
        self.counting.fetch_add(amount, Ordering::Relaxed);
        let (at, began) = (self.since_origin(now), self.began.load(Ordering::Relaxed));
        self.newest.fetch_max(at, Ordering::Relaxed);
        let whole = at.saturating_sub(began) >= nanos(METER_WINDOW);
        // One thread of several closes the window.
        if whole
            && self
                .began
                .compare_exchange(began, at, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            let counted = self.counting.swap(0, Ordering::Relaxed);
            let rate = a_second(counted, at - began);
            self.last.store(rate as u64, Ordering::Relaxed);
        }
    }

    /// Counts the time from `since` to `now` as worked.
    pub fn worked(&self, since: Instant, now: Instant) {
        self.add(nanos(now.saturating_duration_since(since)), now);
    }

    /// Everything counted so far.
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    /// The amount a second lately: that of the last whole window, or of the one being counted
    /// once it is longer than a window; nothing once nothing was counted for a window.
    pub fn per_second(&self, now: Instant) -> f64 {
        let at = self.since_origin(now);
        let since = |time: &AtomicU64| at.saturating_sub(time.load(Ordering::Relaxed));
        let counted_for = since(&self.began);
        if since(&self.newest) >= nanos(METER_WINDOW) {
            0.0
        } else if counted_for >= nanos(METER_WINDOW) {
            a_second(self.counting.load(Ordering::Relaxed), counted_for)
        } else {
            self.last.load(Ordering::Relaxed) as f64
        }
    }

    /// For a meter of working time: the part of one core worked lately, 1.0 being all of it.
    pub fn share(&self, now: Instant) -> f64 {
        self.per_second(now) / NANOS_PER_SECOND
    }

    fn since_origin(&self, now: Instant) -> u64 {
        nanos(now.saturating_duration_since(self.origin))
    }
}

fn nanos(time: Duration) -> u64 {
    u64::try_from(time.as_nanos()).unwrap_or(u64::MAX)
}

fn a_second(amount: u64, nanos: u64) -> f64 {
    amount as f64 * NANOS_PER_SECOND / nanos.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const TENTH: Duration = Duration::from_millis(100);

    #[test]
    fn a_steady_worker_s_share_is_what_it_works_of_each_second() {
        let start = Instant::now();
        let meter = Meter::new(start);
        for tenth in 0..30u32 {
            let from = start + TENTH * tenth;
            meter.worked(from, from + Duration::from_millis(25));
        }
        let share = meter.share(start + TENTH * 30);
        assert!((0.24..=0.28).contains(&share), "{share}");
        assert_eq!(meter.total(), 30 * 25_000_000);
    }

    #[test]
    fn a_worker_that_stopped_falls_to_nothing_without_counting_again() {
        let start = Instant::now();
        let meter = Meter::new(start);
        for tenth in 0..20u32 {
            meter.worked(start + TENTH * tenth, start + TENTH * (tenth + 1));
        }
        assert!(meter.share(start + TENTH * 20) > 0.9);
        // Also a burst that ended in the middle of a window is over, not spread thin.
        meter.add(5_000_000_000, start + TENTH * 20);
        assert_eq!(meter.share(start + TENTH * 30), 0.0);
        assert_eq!(meter.share(start + Duration::from_secs(60)), 0.0);
    }

    #[test]
    fn several_threads_count_into_one_meter_and_nothing_is_lost() {
        let start = Instant::now();
        let meter = Meter::new(start);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for step in 0..10_000u32 {
                        meter.add(1, start + Duration::from_millis(1) * step);
                    }
                });
            }
        });
        assert_eq!(meter.total(), 40_000);
    }
}

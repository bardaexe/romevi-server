// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The download rates the owner sets (`assets_download_kib_player`, `assets_download_kib_total`):
//! token buckets that say how long to wait before sending a piece. The clock is passed in, so the
//! tests need no real time.

use std::time::{Duration, Instant};

/// How many seconds of a rate a bucket holds when full: the burst a download may start with.
const BURST_SECONDS: u64 = 1;

/// A token bucket: `rate` bytes a second, at most a second's worth saved. The default has no
/// rate: it never waits.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bucket {
    /// Bytes a second; 0 means no limit.
    rate: u64,
    /// Bytes that may go now; below zero, owed.
    tokens: i128,
    last: Option<Instant>,
}

impl Bucket {
    /// A bucket of `rate` bytes a second, full (the tests start from one).
    #[cfg(test)]
    pub(crate) fn new(rate: u64) -> Self {
        Self {
            rate,
            tokens: i128::from(rate.saturating_mul(BURST_SECONDS)),
            last: None,
        }
    }

    /// Change the rate (the owner set it again); what is saved stays within the new burst.
    pub(crate) fn set_rate(&mut self, rate: u64) {
        if rate != self.rate {
            self.rate = rate;
            self.tokens = self
                .tokens
                .min(i128::from(rate.saturating_mul(BURST_SECONDS)));
        }
    }

    /// Take `bytes` at `now`: how long to wait before sending them (zero when they may go at
    /// once). The bytes are counted either way, so the next piece waits for these too.
    pub(crate) fn take(&mut self, bytes: u64, now: Instant) -> Duration {
        if self.rate == 0 {
            return Duration::ZERO;
        }
        let rate = i128::from(self.rate);
        if let Some(last) = self.last {
            let earned = now.saturating_duration_since(last).as_nanos() as i128 * rate
                / i128::from(NANOS_PER_SECOND);
            self.tokens = (self.tokens + earned).min(rate * i128::from(BURST_SECONDS));
        }
        self.last = Some(now);
        self.tokens -= i128::from(bytes);
        if self.tokens >= 0 {
            return Duration::ZERO;
        }
        let owed = u64::try_from(-self.tokens).unwrap_or(u64::MAX);
        Duration::from_nanos(
            u64::try_from(u128::from(owed) * u128::from(NANOS_PER_SECOND) / u128::from(self.rate))
                .unwrap_or(u64::MAX),
        )
    }
}

/// Nanoseconds in a second.
const NANOS_PER_SECOND: u32 = 1_000_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_rate_never_waits() {
        let mut bucket = Bucket::new(0);
        assert_eq!(bucket.take(u64::MAX, Instant::now()), Duration::ZERO);
    }

    #[test]
    fn a_rate_lets_a_burst_go_then_spaces_the_rest() {
        let start = Instant::now();
        let mut bucket = Bucket::new(1000);
        // A second's worth goes at once.
        assert_eq!(bucket.take(1000, start), Duration::ZERO);
        // Then 500 more bytes wait half a second.
        assert_eq!(bucket.take(500, start), Duration::from_millis(500));
        // Half a second later they are paid; the next 500 wait another half.
        let later = start + Duration::from_millis(500);
        assert_eq!(bucket.take(500, later), Duration::from_millis(500));
        // A long pause saves at most one second's worth.
        let much_later = later + Duration::from_secs(60);
        assert_eq!(bucket.take(1500, much_later), Duration::from_millis(500));
    }

    #[test]
    fn a_lower_rate_caps_what_was_saved() {
        let start = Instant::now();
        let mut bucket = Bucket::new(10_000);
        bucket.set_rate(100);
        assert_eq!(bucket.take(100, start), Duration::ZERO);
        assert_eq!(bucket.take(100, start), Duration::from_secs(1));
    }
}

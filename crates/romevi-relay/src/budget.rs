// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A token bucket: so much a second, with a burst. Pure: the time is an argument.

use std::time::Instant;

/// Tokens refilled at a steady rate up to a burst; taking more than there are is refused.
#[derive(Clone, Copy, Debug)]
pub struct Bucket {
    per_second: f64,
    burst: f64,
    tokens: f64,
    at: Instant,
}

impl Bucket {
    /// A full bucket of `burst` tokens, refilled at `per_second`.
    pub fn new(now: Instant, per_second: f64, burst: f64) -> Self {
        Self {
            per_second,
            burst,
            tokens: burst,
            at: now,
        }
    }

    /// A full bucket whose burst is one second's worth.
    pub fn per_second(now: Instant, per_second: f64) -> Self {
        Self::new(now, per_second, per_second)
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.per_second).min(self.burst);
        self.at = self.at.max(now);
    }

    /// Takes `amount` tokens if there are that many.
    pub fn take(&mut self, now: Instant, amount: f64) -> bool {
        self.refill(now);
        if self.tokens < amount {
            return false;
        }
        self.tokens -= amount;
        true
    }

    /// Whether the bucket is full again (nothing taken that has not come back).
    pub fn full(&mut self, now: Instant) -> bool {
        self.refill(now);
        self.tokens >= self.burst
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_bucket_gives_its_burst_then_its_rate() {
        let start = Instant::now();
        let mut bucket = Bucket::new(start, 8.0, 16.0);
        assert!((0..16).all(|_| bucket.take(start, 1.0)));
        assert!(!bucket.take(start, 1.0));
        let later = start + Duration::from_millis(250);
        assert!(bucket.take(later, 1.0) && bucket.take(later, 1.0));
        assert!(!bucket.take(later, 1.0));
        assert!(!bucket.full(later));
        assert!(bucket.full(start + Duration::from_secs(10)));
        assert!(!bucket.take(start + Duration::from_secs(10), 17.0));
    }

    #[test]
    fn time_going_back_takes_nothing_back() {
        let start = Instant::now() + Duration::from_secs(1);
        let mut bucket = Bucket::per_second(start, 2.0);
        assert!(bucket.take(start, 2.0));
        assert!(!bucket.take(start - Duration::from_secs(1), 1.0));
    }
}

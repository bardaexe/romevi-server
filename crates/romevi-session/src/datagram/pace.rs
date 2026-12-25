// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How often syncs go and are taken: one every so often on average, each allowed a little early.
//!
//! "Not sooner than 50 ms after the last" halves the rate of a sender that keeps to 50 ms: a
//! timer or a line that is early by a millisecond has that one refused, and the next is 100 ms
//! after the last. So the time the next is due moves on by the spacing from when this one was
//! due, not from when it came, and one is allowed up to some slack before it is due.

use std::time::{Duration, Instant};

/// When the next is due.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    due: Instant,
}

impl Pace {
    /// The first may go at `now`.
    pub fn new(now: Instant) -> Self {
        Self { due: now }
    }

    /// Whether one may go at `now`, up to `slack` before it is due.
    pub fn allows(&self, now: Instant, slack: Duration) -> bool {
        now + slack >= self.due
    }

    /// One went at `now`: the next is due `spacing` later.
    pub fn went(&mut self, now: Instant, spacing: Duration) {
        self.due = self.due.max(now) + spacing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPACING: Duration = Duration::from_millis(50);
    const SLACK: Duration = Duration::from_millis(100);

    #[test]
    fn a_steady_sender_on_a_jittery_line_loses_none() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        for n in 0..200u32 {
            // Up to 90 ms late, in no order a spacing would allow.
            let now = start + SPACING * n + Duration::from_millis(u64::from(n * 37 % 90));
            assert!(pace.allows(now, SLACK), "{n}");
            pace.went(now, SPACING);
        }
    }

    #[test]
    fn a_fast_sender_gets_no_more_than_the_rate_and_a_short_burst() {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let taken = (0..1000u64)
            .filter(|n| {
                let now = start + Duration::from_millis(*n);
                let allowed = pace.allows(now, SLACK);
                if allowed {
                    pace.went(now, SPACING);
                }
                allowed
            })
            .count();
        assert_eq!(taken, 22, "20 a second and a burst of 2");
    }
}

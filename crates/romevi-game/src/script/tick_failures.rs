// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When the framework's frame tick has failed too often to go on. One panic is gone on from: the
//! next frame runs the tick again. Many in a short while mean the framework cannot run its frame,
//! and the session ends rather than leave the player in a world that no longer moves while the
//! server still counts them in. A rule without the game: the time is an argument.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How many of the tick's failures within [`FAILURE_WINDOW`] end the session.
pub const FAILURE_LIMIT: usize = 5;

/// The while [`FAILURE_LIMIT`] failures are counted in: a failure older than this is forgotten.
pub const FAILURE_WINDOW: Duration = Duration::from_secs(30);

/// What to do after a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Run the tick again next frame; `recent` failures are within the window, this one counted.
    Retry { recent: usize },
    /// The tick has failed [`FAILURE_LIMIT`] times within [`FAILURE_WINDOW`]: give up.
    GiveUp,
}

/// The times of the tick's recent failures, oldest first.
#[derive(Debug, Default)]
pub struct TickFailures {
    at: VecDeque<Instant>,
}

impl TickFailures {
    pub const fn new() -> Self {
        Self {
            at: VecDeque::new(),
        }
    }

    /// The tick failed at `now`.
    pub fn failed(&mut self, now: Instant) -> Verdict {
        while self
            .at
            .front()
            .is_some_and(|&first| now.saturating_duration_since(first) >= FAILURE_WINDOW)
        {
            self.at.pop_front();
        }
        self.at.push_back(now);
        if self.at.len() >= FAILURE_LIMIT {
            Verdict::GiveUp
        } else {
            Verdict::Retry {
                recent: self.at.len(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_failure_is_gone_on_from() {
        let mut failures = TickFailures::new();
        assert_eq!(
            failures.failed(Instant::now()),
            Verdict::Retry { recent: 1 }
        );
    }

    #[test]
    fn failures_in_quick_succession_give_up_at_the_limit() {
        let start = Instant::now();
        let mut failures = TickFailures::new();
        for count in 1..FAILURE_LIMIT {
            let now = start + Duration::from_millis(count as u64);
            assert_eq!(failures.failed(now), Verdict::Retry { recent: count });
        }
        let now = start + Duration::from_millis(FAILURE_LIMIT as u64);
        assert_eq!(failures.failed(now), Verdict::GiveUp);
    }

    #[test]
    fn failures_spread_wider_than_the_window_never_give_up() {
        let start = Instant::now();
        let mut failures = TickFailures::new();
        for count in 0..FAILURE_LIMIT as u32 * 4 {
            let now = start + FAILURE_WINDOW * count;
            assert_eq!(failures.failed(now), Verdict::Retry { recent: 1 });
        }
    }

    #[test]
    fn a_failure_just_inside_the_window_still_counts() {
        let start = Instant::now();
        let mut failures = TickFailures::new();
        let step = FAILURE_WINDOW / FAILURE_LIMIT as u32 - Duration::from_millis(1);
        let mut verdict = Verdict::Retry { recent: 0 };
        for count in 0..FAILURE_LIMIT as u32 {
            verdict = failures.failed(start + step * count);
        }
        assert_eq!(verdict, Verdict::GiveUp);
    }

    #[test]
    fn a_clock_that_goes_back_does_not_panic() {
        let start = Instant::now() + FAILURE_WINDOW;
        let mut failures = TickFailures::new();
        failures.failed(start);
        assert_eq!(
            failures.failed(start - Duration::from_secs(1)),
            Verdict::Retry { recent: 2 }
        );
    }
}

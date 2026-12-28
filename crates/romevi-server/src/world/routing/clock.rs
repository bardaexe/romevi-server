// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A routing bucket's own clock: a reading, when it was taken, whether it runs and how fast.
use std::time::Instant;

/// Seconds in a day.
pub(super) const DAY: u64 = 86_400;
/// Seconds in a day, for the clock's arithmetic.
const DAY_SECONDS: f64 = DAY as f64;
/// Milliseconds in a second.
const MILLIS_PER_SECOND: f64 = 1000.0;

/// A bucket's own clock: a reading, when it was taken, whether it runs, and how many times faster
/// than real time.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clock {
    pub(super) seconds: u32,
    pub(super) since: Instant,
    pub(super) frozen: bool,
    pub(super) speed: f32,
}

impl Clock {
    /// The time of day at `now`: the reading, and what the clock ran since at its speed. Whole
    /// milliseconds, so a whole speed counts exactly.
    pub(super) fn at(&self, now: Instant) -> u32 {
        if self.frozen {
            return self.seconds;
        }
        let elapsed = now.saturating_duration_since(self.since).as_millis() as f64;
        let advanced = elapsed * f64::from(self.speed) / MILLIS_PER_SECOND;
        ((f64::from(self.seconds) + advanced) % DAY_SECONDS) as u32
    }

    /// The game seconds the clock, as it is now, ran from `since` to `now`: none while it is
    /// frozen. Whole milliseconds, as [`Clock::at`].
    pub(super) fn ran(&self, since: Instant, now: Instant) -> f64 {
        if self.frozen {
            return 0.0;
        }
        let elapsed = now.saturating_duration_since(since).as_millis() as f64;
        elapsed * f64::from(self.speed) / MILLIS_PER_SECOND
    }

    /// A new reading at `now`, the time going on from where it is: what every change of the
    /// clock starts from.
    pub(super) fn read_again(&mut self, now: Instant) {
        self.seconds = self.at(now);
        self.since = now;
    }

    /// Run at `speed` from `now` on; the time goes on from where it is.
    pub(super) fn set_speed(&mut self, speed: f32, now: Instant) {
        self.read_again(now);
        self.speed = speed;
    }
}

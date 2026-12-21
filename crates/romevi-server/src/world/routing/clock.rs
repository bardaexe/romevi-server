// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A routing bucket's own clock: a reading, when it was taken, and whether it runs.
use std::time::Instant;

/// The server's clock runs this many times faster than real time (`world`).
const CLOCK_RATE: u64 = 30;
/// Seconds in a day.
pub(super) const DAY: u64 = 86_400;
/// Milliseconds in a second.
const MILLIS_PER_SECOND: u64 = 1000;

/// A bucket's own clock: a reading, when it was taken, and whether it runs.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clock {
    pub(super) seconds: u32,
    pub(super) since: Instant,
    pub(super) frozen: bool,
}

impl Clock {
    pub(super) fn at(&self, now: Instant) -> u32 {
        if self.frozen {
            return self.seconds;
        }
        let elapsed = now.saturating_duration_since(self.since).as_millis() as u64;
        ((u64::from(self.seconds) + elapsed * CLOCK_RATE / MILLIS_PER_SECOND) % DAY) as u32
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How much of something may come in a while: so many a second, with a burst saved up while
//! nothing came, so what a stalled connection delivers at once still counts as one after another.
use std::time::Instant;

/// What is left of one allowance.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Allowance {
    left: f32,
    at: Instant,
}

impl Allowance {
    /// A full one: `burst`.
    pub(crate) fn full(burst: f32, now: Instant) -> Self {
        Self {
            left: burst,
            at: now,
        }
    }

    /// Take one at `now`; `per_second` come back, up to `burst`. False when none is left.
    pub(crate) fn take(&mut self, (per_second, burst): (f32, f32), now: Instant) -> bool {
        let since = now.saturating_duration_since(self.at).as_secs_f32();
        self.left = (self.left + since * per_second).min(burst);
        self.at = now;
        if self.left < 1.0 {
            return false;
        }
        self.left -= 1.0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_burst_is_taken_at_once_and_comes_back_with_time() {
        let start = Instant::now();
        let rate = (2.0, 4.0);
        let mut allowance = Allowance::full(4.0, start);
        for _ in 0..4 {
            assert!(allowance.take(rate, start));
        }
        assert!(!allowance.take(rate, start));
        assert!(allowance.take(rate, start + Duration::from_millis(500)));
        assert!(!allowance.take(rate, start + Duration::from_millis(501)));
        // No more is saved up than the burst.
        let later = start + Duration::from_secs(60);
        for _ in 0..4 {
            assert!(allowance.take(rate, later));
        }
        assert!(!allowance.take(rate, later));
    }
}

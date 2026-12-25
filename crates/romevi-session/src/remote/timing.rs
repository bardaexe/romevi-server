// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! When a player's sample was taken, told from the sample itself.
//!
//! A view stamps a sample with when the server had it, so a line that carries one sample 20 ms
//! slower than the next makes an even run look like one that slows down and speeds up. But a
//! moving sample says how fast its player goes: how far they came since the last one, at the
//! speed both say, is how long it took. The stamp is still the bound: a sample was not taken
//! after the server had it, nor more than [`MOST_EARLIER`] before, and the reckoned time leans
//! towards it ([`LEAN`]), so an error does not add up.

use super::MS_PER_SECOND;

/// Slower than this, in metres a second, a sample says too little of the time it took.
const TELLS: f32 = 1.0;
/// How much earlier than its stamp a sample may be reckoned to be, in milliseconds.
const MOST_EARLIER: f64 = 150.0;
/// The share of the way to the stamp the reckoned time goes with each sample.
const LEAN: f64 = 0.05;
/// The least time between two samples, in milliseconds.
const LEAST: f64 = 1.0;

/// When a sample stamped `at` was taken: `went` metres after the one taken at `last`, the two
/// moving at `speeds` (metres a second).
pub(super) fn taken(at: f64, last: f64, went: f32, speeds: [f32; 2]) -> f64 {
    let speed = (speeds[0] + speeds[1]) / 2.0;
    if speeds[0].min(speeds[1]) < TELLS || !went.is_finite() {
        return at;
    }
    let told = last + f64::from(went / speed) * MS_PER_SECOND;
    let leaning = told + (at - told) * LEAN;
    leaning.max(at - MOST_EARLIER).max(last + LEAST).min(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_even_run_over_an_uneven_line_is_even_again() {
        // 7 m/s, a sample every 50 ms, each up to 40 ms on the way: the stamps are 33 to 73 ms
        // apart, the reckoned times within 9 of the truth.
        let (mut last, mut gaps) = (0.0, Vec::new());
        for n in 1..200u32 {
            let at = f64::from(n * 50 + n * 23 % 40);
            let when = taken(at, last, 0.35, [7.0, 7.0]);
            assert!(when <= at);
            gaps.push(when - last);
            last = when;
        }
        assert!(gaps[40..].iter().all(|gap| (gap - 50.0).abs() < 9.0));
    }

    #[test]
    fn a_sample_that_says_little_or_is_off_keeps_to_its_stamp() {
        // Setting off, or standing.
        assert_eq!(taken(100.0, 50.0, 0.1, [0.0, 4.0]), 100.0);
        // Farther than its speed explains: never after its stamp.
        assert_eq!(taken(100.0, 50.0, 3.0, [5.0, 5.0]), 100.0);
        // A speed twice the real one: the time falls behind, and no more than so far.
        let mut last = 0.0;
        for n in 1..500u32 {
            last = taken(f64::from(n * 50), last, 0.1, [4.0, 4.0]);
        }
        assert_eq!(last, 499.0 * 50.0 - MOST_EARLIER);
    }
}

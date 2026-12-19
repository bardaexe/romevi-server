// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each running resource's script time per second, for the console's `resources`: how long its
//! scripts ran (events, timers, threads and commands together) per second of real time over
//! the last [`WINDOW`] or more. Every resource's scripts run on one thread, so these add up to
//! how busy that thread is.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// The least real time a figure is measured over: shorter, a single slow call would swing it.
pub(super) const WINDOW: Duration = Duration::from_secs(2);

/// Microseconds in a second: the unit the figures are kept in is microseconds per second.
const MICROS_PER_SECOND: u128 = 1_000_000;

/// The resources' script time at one moment, and the figures last worked out.
#[derive(Default)]
pub(super) struct ScriptTime {
    /// When the totals were read, and each resource's total then.
    sample: Option<(Instant, BTreeMap<String, Duration>)>,
    /// Microseconds of script time per second, by resource.
    rates: BTreeMap<String, u64>,
}

impl ScriptTime {
    /// The totals read at `now`. Once [`WINDOW`] has passed since the kept sample, the figures
    /// are worked out again and `totals` is kept in its place; sooner, nothing changes. A
    /// resource that was not running at the kept sample (or restarted since) has no figure yet.
    pub(super) fn update(&mut self, now: Instant, totals: BTreeMap<String, Duration>) {
        let Some((at, before)) = &self.sample else {
            self.sample = Some((now, totals));
            return;
        };
        let over = now.saturating_duration_since(*at);
        if over < WINDOW {
            return;
        }
        self.rates = totals
            .iter()
            .filter_map(|(name, total)| {
                let earlier = before.get(name).filter(|earlier| *earlier <= total)?;
                Some((
                    name.clone(),
                    per_second(total.saturating_sub(*earlier), over),
                ))
            })
            .collect();
        self.sample = Some((now, totals));
    }

    /// The resource's script time in microseconds per second, once it has one.
    pub(super) fn rate(&self, name: &str) -> Option<u64> {
        self.rates.get(name).copied()
    }
}

/// `ran` of script time over `over` of real time, in microseconds per second.
fn per_second(ran: Duration, over: Duration) -> u64 {
    let over = over.as_nanos().max(1);
    u64::try_from(ran.as_nanos() * MICROS_PER_SECOND / over).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(pairs: &[(&str, u64)]) -> BTreeMap<String, Duration> {
        pairs
            .iter()
            .map(|(name, ms)| ((*name).to_owned(), Duration::from_millis(*ms)))
            .collect()
    }

    #[test]
    fn a_figure_comes_once_a_window_has_passed() {
        let start = Instant::now();
        let mut time = ScriptTime::default();
        time.update(start, totals(&[("chat", 10)]));
        assert_eq!(time.rate("chat"), None);
        time.update(start + WINDOW / 2, totals(&[("chat", 30)]));
        assert_eq!(time.rate("chat"), None, "too soon: nothing is worked out");
        time.update(start + WINDOW * 2, totals(&[("chat", 50)]));
        // 40 ms over 4 s: 10 ms a second.
        assert_eq!(time.rate("chat"), Some(10_000));
    }

    #[test]
    fn a_resource_new_or_restarted_since_the_sample_waits_for_the_next() {
        let start = Instant::now();
        let mut time = ScriptTime::default();
        time.update(start, totals(&[("chat", 500)]));
        time.update(start + WINDOW, totals(&[("chat", 3), ("race", 4)]));
        assert_eq!(time.rate("chat"), None);
        assert_eq!(time.rate("race"), None);
        time.update(start + WINDOW * 2, totals(&[("chat", 5), ("race", 4)]));
        assert_eq!(time.rate("chat"), Some(1_000));
        assert_eq!(time.rate("race"), Some(0));
    }
}

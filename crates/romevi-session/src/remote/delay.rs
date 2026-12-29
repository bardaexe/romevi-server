// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each other player's own playback delay, measured from their samples as they arrive.
//!
//! A game draws another player some milliseconds behind the server's newest state, so that the
//! sample after the moment drawn has nearly always arrived. One fixed delay fits a player on a
//! good line; a player whose samples come late now and then, or seldom, used up that room and was
//! carried on by their velocity, then pulled back when the late sample came.
//!
//! **What is measured.** Views are stamped by the server, not by the player's game: a sample of
//! theirs shows in a view at the server's time of the first view made after the server had it.
//! A late sender therefore shows as a longer gap between two *changed* samples on the server's
//! clock (the views in between repeat the old one), and a late view as an arrival later than the
//! earliest the clock estimate has seen. A changed sample at server time `at`, after the
//! previous changed one at `before`, is drawn on time only if it has arrived when the moment
//! drawn passes `before`; with a delay `D` that is when the server's time here is `before + D`.
//! It arrives at `at + late`, where `late` is how much later than the fastest view its view came.
//! So it needs `D >= (at - before) + late`. (`at` is when the sample was taken, as `timing`
//! reckons it; what its stamp is later than that counts as lateness.)
//!
//! **What is asked for.** Of the moving samples measured, the send interval is the median gap;
//! each sample's lateness is how much later than that rhythm it could be used
//! (`gap + late - interval`). The delay asked for is the interval plus the 90th percentile of the
//! lateness plus [`LATENESS_MARGIN`], between [`LEAST_PLAYBACK_DELAY`] and
//! [`MAX_PLAYBACK_DELAY`]. The percentile is counted over time: each sample weighs as much as the
//! gap it ends, so the delay covers the player 90 % of the time. (A sender's stall shows on the
//! server's clock as one long gap, the samples it held back overwritten by the newest; counted
//! by samples it would weigh as one in many.) A still player's samples are not measured: the
//! server sends their changes less often on purpose, which is no slow sender.
//!
//! **How it moves.** The delay in use follows what is asked for at most [`DELAY_RISE`]
//! milliseconds a millisecond up and [`DELAY_FALL`] down, continuously in this game's time: a
//! late burst is covered at once (the copy plays at 0.85 times speed meanwhile), and the copy is
//! not hurried on the moment the line is quiet again (1.05 times speed, too little to see).

use std::collections::VecDeque;

/// The least time behind the newest state another player is drawn, in milliseconds: one update at
/// the fastest pace and [`LATENESS_MARGIN`].
pub const LEAST_PLAYBACK_DELAY: f64 = 30.0;
/// The delay before enough samples came to measure: one update at 20 a second and
/// [`LATENESS_MARGIN`].
pub const FIRST_PLAYBACK_DELAY: f64 = 60.0;
/// How much less than what its samples ask for a vehicle is drawn behind, in milliseconds. It has
/// weight: its speed and how that changes say well where it is this little later (`curve`), and
/// at the speeds it goes every millisecond behind is centimetres of road.
pub(super) const VEHICLE_LEAD: f64 = 50.0;
/// The longest a player is drawn behind, in milliseconds: past this, carrying a player on by
/// their velocity errs less than drawing them that late.
pub const MAX_PLAYBACK_DELAY: f64 = 250.0;
/// How fast the delay in use grows towards what is asked for: milliseconds a millisecond.
pub const DELAY_RISE: f64 = 0.15;
/// How fast it shrinks: milliseconds a millisecond.
pub const DELAY_FALL: f64 = 0.05;
/// Room past the 90th percentile of lateness, in milliseconds.
pub const LATENESS_MARGIN: f64 = 10.0;
/// Moving samples measured, newest kept: this many, and as many more as fit in
/// [`MEASURED_SPAN`]...
const MEASURED: usize = 64;
/// ...milliseconds: about what the first are at 20 a second. What a line does now and then is
/// remembered as long at a faster pace.
const MEASURED_SPAN: f64 = 3200.0;
/// Fewer measured samples than this say nothing yet: the delay stays the least.
const FIRST_MEASURED: usize = 8;
/// A gap longer than this, in milliseconds, is a pause (the player stood, or was out of range a
/// moment), not a slow sender: it is not measured.
const LONGEST_GAP: f64 = 1000.0;
/// The percentile of lateness the delay covers.
const COVERED_PERCENT: usize = 90;
/// The median, as a percentile.
const MEDIAN_PERCENT: usize = 50;
/// The whole, in percent.
const PERCENT: usize = 100;
/// A sample faster than this over the ground, in metres a second, is moving.
const MOVING_SPEED: f32 = 0.3;

/// One moving sample as it arrived: the gap since the changed sample before it, on the
/// server's clock, and how much later than the fastest view its view came, in milliseconds.
#[derive(Clone, Copy, Debug)]
struct Arrival {
    gap: f64,
    late: f64,
}

/// One player's measured delay.
#[derive(Debug)]
pub(super) struct Delay {
    measured: VecDeque<Arrival>,
    /// The newest changed sample: its server time and whether it was moving.
    last: Option<(f64, bool)>,
    /// The delay in use at `since` (this game's milliseconds), and what is asked for now.
    from: f64,
    since: f64,
    wanted: f64,
    /// How much less than what the samples ask for it is.
    lead: f64,
}

/// How a player's moving samples have been arriving, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrivals {
    /// The time between two of them, as a rule.
    pub every: f64,
    /// How much later than that rhythm they come, 90 % of the time.
    pub late: f64,
}

impl Default for Delay {
    fn default() -> Self {
        Self {
            measured: VecDeque::new(),
            last: None,
            from: FIRST_PLAYBACK_DELAY,
            since: 0.0,
            wanted: FIRST_PLAYBACK_DELAY,
            lead: 0.0,
        }
    }
}

impl Delay {
    /// The delay of something drawn `lead` milliseconds less behind than its samples ask for.
    pub(super) fn ahead(lead: f64) -> Self {
        let first = (FIRST_PLAYBACK_DELAY - lead).max(0.0);
        Self {
            from: first,
            wanted: first,
            lead,
            ..Self::default()
        }
    }

    /// From the next sample on it is drawn `lead` milliseconds less behind: a player who got
    /// into a vehicle, or out.
    pub(super) fn set_lead(&mut self, lead: f64) {
        self.lead = lead;
    }

    /// A changed sample arrived at this game's `local` milliseconds: taken `at`
    /// ([`super::timing`]), here `late` milliseconds later than the fastest would be, `velocity`
    /// its player's.
    pub(super) fn arrived(&mut self, at: f64, late: f64, velocity: [f32; 3], local: f64) {
        let moving = velocity[0].hypot(velocity[1]) > MOVING_SPEED;
        if let Some((before, was_moving)) = self.last {
            let gap = at - before;
            if moving && was_moving && gap > 0.0 && gap <= LONGEST_GAP {
                self.measured.push_back(Arrival {
                    gap,
                    late: late.max(0.0),
                });
                self.forget();
            }
        }
        self.last = Some((at, moving));
        self.from = self.at(local);
        self.since = local;
        self.wanted = self.asked();
    }

    /// The oldest measured samples past [`MEASURED`] and [`MEASURED_SPAN`] go.
    fn forget(&mut self) {
        let mut span: f64 = self.measured.iter().map(|arrival| arrival.gap).sum();
        while self.measured.len() > MEASURED
            && let Some(oldest) = self.measured.front().map(|arrival| arrival.gap)
            && span - oldest >= MEASURED_SPAN
        {
            span -= oldest;
            self.measured.pop_front();
        }
    }

    /// The delay in use at this game's `local` milliseconds.
    pub(super) fn at(&self, local: f64) -> f64 {
        let elapsed = (local - self.since).max(0.0);
        let step = (self.wanted - self.from).clamp(-DELAY_FALL * elapsed, DELAY_RISE * elapsed);
        self.from + step
    }

    /// How the measured samples arrived; none while they are too few to say.
    pub(super) fn arrivals(&self) -> Option<Arrivals> {
        if self.measured.len() < FIRST_MEASURED {
            return None;
        }
        let mut gaps: Vec<f64> = self.measured.iter().map(|arrival| arrival.gap).collect();
        gaps.sort_by(f64::total_cmp);
        let every = gaps[(gaps.len() - 1) * MEDIAN_PERCENT / PERCENT];
        let lateness = self
            .measured
            .iter()
            .map(|arrival| (arrival.gap + arrival.late - every, arrival.gap));
        let late = over_time(lateness.collect(), COVERED_PERCENT).max(0.0);
        Some(Arrivals { every, late })
    }

    /// The delay the measured samples ask for.
    fn asked(&self) -> f64 {
        let asked = self.arrivals().map_or(FIRST_PLAYBACK_DELAY, |arrivals| {
            (arrivals.every + arrivals.late + LATENESS_MARGIN)
                .clamp(LEAST_PLAYBACK_DELAY, MAX_PLAYBACK_DELAY)
        });
        (asked - self.lead).max(0.0)
    }
}

/// The `percent`th percentile of `values`, each `(value, weight)` counting as much as its weight:
/// the least value that, with every smaller one, weighs at least `percent` of the whole.
fn over_time(mut values: Vec<(f64, f64)>, percent: usize) -> f64 {
    values.sort_by(|a, b| a.0.total_cmp(&b.0));
    let whole: f64 = values.iter().map(|(_, weight)| weight).sum();
    let wanted = whole * percent as f64 / PERCENT as f64;
    let mut sum = 0.0;
    for (value, weight) in &values {
        sum += weight;
        if sum >= wanted {
            return *value;
        }
    }
    values.last().map_or(0.0, |(value, _)| *value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOVING: [f32; 3] = [5.0, 0.0, 0.0];
    const STILL: [f32; 3] = [0.0; 3];

    /// `count` moving samples every `every` server milliseconds, sample `n`'s view arriving
    /// `late(n)` later than the fastest.
    fn run(count: u32, every: u32, late: impl Fn(u32) -> u32) -> Delay {
        let mut delay = Delay::default();
        for n in 0..count {
            let at = f64::from(n * every);
            let late = f64::from(late(n));
            delay.arrived(at, late, MOVING, at + late);
        }
        delay
    }

    /// A stall now and then: of 18 samples, four come 120 ms late, then the line catches up.
    fn stalls(n: u32) -> u32 {
        [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 120, 120, 120, 120, 70, 20,
        ][(n % 18) as usize]
    }

    #[test]
    fn a_steady_player_stays_at_the_least() {
        assert_eq!(run(100, 50, |_| 0).asked(), 60.0);
        assert_eq!(run(200, 25, |_| 0).asked(), 35.0);
        assert_eq!(run(300, 16, |_| 0).asked(), LEAST_PLAYBACK_DELAY);
        // A little jitter asks for its own room.
        assert_eq!(run(100, 50, |n| (n * 7) % 20).asked(), 78.0);
    }

    #[test]
    fn a_vehicle_is_asked_less_by_its_lead_and_never_less_than_nothing() {
        let asked = |late: f64| {
            let mut delay = Delay::ahead(VEHICLE_LEAD);
            for n in 0..200u32 {
                let at = f64::from(n * 25);
                let late = if n % 4 == 0 { late } else { 0.0 };
                delay.arrived(at, late, MOVING, at + late);
            }
            delay.asked()
        };
        // The interval, the lateness and the margin, less the lead.
        assert_eq!(asked(0.0), 0.0);
        assert_eq!(asked(25.0), 10.0);
        assert_eq!(asked(75.0), 60.0);
    }

    #[test]
    fn a_late_or_slow_player_is_asked_more_and_never_past_the_most() {
        // On the server's clock a stalled sample comes in a later view: its gap grows by the
        // stall. Every 50 ms, a gap of 50 plus 120 at the 90th percentile, and 10 to spare.
        let mut delay = Delay::default();
        for n in 0..72u32 {
            let at = f64::from(n * 50 + stalls(n));
            delay.arrived(at, 0.0, MOVING, at);
        }
        assert_eq!(delay.asked(), 180.0);
        // A late view is the same need, from the viewer's side.
        assert_eq!(run(72, 50, stalls).asked(), 180.0);
        // Seldom: 7 a second asks for its interval and the margin.
        assert_eq!(run(70, 143, |_| 0).asked(), 153.0);
        assert_eq!(run(40, 300, |_| 0).asked(), MAX_PLAYBACK_DELAY);
    }

    #[test]
    fn it_rises_fast_and_falls_slowly_in_this_game_s_time() {
        // Late views from the start: once eight are measured it asks for 180, and the delay in
        // use climbs 15 ms in 100 ms of this game's time, no more.
        let mut delay = Delay::default();
        for n in 0..9u32 {
            let at = f64::from(n * 50);
            delay.arrived(at, 120.0, MOVING, at + 120.0);
        }
        let since = 8.0 * 50.0 + 120.0;
        assert_eq!(delay.asked(), 180.0);
        assert!((delay.at(since + 100.0) - 75.0).abs() < 1e-9);
        assert!((delay.at(since + 1000.0) - 180.0).abs() < 1e-9);
        // On time again for long enough to fill what is measured: it comes down 5 ms in 100.
        for n in 9..80u32 {
            let at = f64::from(n * 50) + 1000.0;
            delay.arrived(at, 0.0, MOVING, at);
        }
        let quiet = 79.0 * 50.0 + 1000.0;
        assert_eq!(delay.asked(), 60.0);
        let (now, later) = (delay.at(quiet), delay.at(quiet + 100.0));
        assert!(now > 60.0);
        assert!((now - later - 5.0).abs() < 1e-9, "{now} -> {later}");
    }

    #[test]
    fn a_still_player_is_no_slow_sender() {
        // Standing: a changed sample every 250 ms (the server sends a still player less often).
        let mut delay = Delay::default();
        for n in 0..40u32 {
            let at = f64::from(n * 250);
            delay.arrived(at, 0.0, STILL, at);
        }
        assert_eq!(delay.asked(), FIRST_PLAYBACK_DELAY);
        // The first step after standing is not a gap either; nor is a long pause.
        delay.arrived(10_100.0, 0.0, MOVING, 10_100.0);
        delay.arrived(12_000.0, 0.0, MOVING, 12_000.0);
        assert!(delay.measured.is_empty());
    }
}

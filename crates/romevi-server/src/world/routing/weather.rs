// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A bucket's weather, and its change from one weather to another over a while: the games show
//! both, the new one more and more, until it is the only one.
use std::time::{Duration, Instant};

use romevi_session::shared_world::{Blend, MAX_BLEND_MS};

/// How far along a change the new weather starts to show more than the old one.
const HALFWAY: u128 = 2;

/// A bucket's weather: the one it has (the game's key; 0 the game's own), and the change to it
/// under way, if any.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Weather {
    pub(crate) key: u32,
    change: Option<Change>,
}

/// A change to the weather's key: from which, since when, and over how long.
#[derive(Clone, Copy, Debug)]
struct Change {
    from: u32,
    since: Instant,
    over: Duration,
}

impl Weather {
    /// `key`, with no change under way.
    pub(crate) const fn holding(key: u32) -> Self {
        Self { key, change: None }
    }

    /// The change under way at `now`, as a game is sent it; none once it is over.
    pub(crate) fn blend(&self, now: Instant) -> Option<Blend> {
        let change = self.change?;
        let elapsed = now.saturating_duration_since(change.since);
        (elapsed < change.over).then(|| Blend {
            from: change.from,
            elapsed_ms: millis(elapsed),
            duration_ms: millis(change.over),
        })
    }

    /// The weather that shows most at `now`: the old one in the first half of a change.
    fn showing(&self, now: Instant) -> u32 {
        match self.change {
            Some(change)
                if now.saturating_duration_since(change.since).as_millis() * HALFWAY
                    < change.over.as_millis() =>
            {
                change.from
            }
            _ => self.key,
        }
    }

    /// Change to `to` over `over` (at most [`MAX_BLEND_MS`]), from the weather that shows most
    /// now. At once when `over` is zero, when either side is the game's own weather (0), which
    /// cannot be blended, or when it is the weather already showing. Asked again for the weather
    /// a change under way leads to (with an `over` that is not zero), that change goes on where
    /// it is: a script that sets the same weather again and again does not start it over.
    pub(crate) fn change_to(&mut self, to: u32, over: Duration, now: Instant) {
        if self.key == to && !over.is_zero() && self.blend(now).is_some() {
            return;
        }
        let from = self.showing(now);
        let over = over.min(Duration::from_millis(u64::from(MAX_BLEND_MS)));
        self.key = to;
        self.change = (!over.is_zero() && from != 0 && to != 0 && from != to).then_some(Change {
            from,
            since: now,
            over,
        });
    }
}

/// Whole milliseconds, at most `u32::MAX`.
fn millis(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);
    const CLEAR: u32 = 11;
    const RAIN: u32 = 22;
    const FOG: u32 = 33;

    #[test]
    fn a_change_blends_from_the_weather_showing_and_ends_on_the_new_one() {
        let start = Instant::now();
        let mut weather = Weather::holding(CLEAR);
        assert_eq!(weather.blend(start), None);
        weather.change_to(RAIN, 30 * SECOND, start);
        assert_eq!(
            weather.key, RAIN,
            "the bucket's weather is the new one at once"
        );
        let blend = |at| weather.blend(start + at);
        assert_eq!(
            blend(10 * SECOND),
            Some(Blend {
                from: CLEAR,
                elapsed_ms: 10_000,
                duration_ms: 30_000
            })
        );
        assert_eq!(blend(30 * SECOND), None, "over");
        // Another change half way: from what shows most then.
        let mut early = weather;
        early.change_to(FOG, 30 * SECOND, start + 14 * SECOND);
        assert_eq!(early.blend(start + 14 * SECOND).unwrap().from, CLEAR);
        let mut late = weather;
        late.change_to(FOG, 30 * SECOND, start + 15 * SECOND);
        assert_eq!(late.blend(start + 15 * SECOND).unwrap().from, RAIN);
    }

    #[test]
    fn asking_again_for_the_weather_a_change_leads_to_lets_it_go_on() {
        let start = Instant::now();
        let mut weather = Weather::holding(CLEAR);
        weather.change_to(RAIN, 30 * SECOND, start);
        let along =
            |weather: &Weather, at| weather.blend(start + at).map(|b| (b.from, b.elapsed_ms));
        // In the first half, where the old weather shows most, and in the second.
        for asked in [10 * SECOND, 20 * SECOND] {
            let mut again = weather;
            again.change_to(RAIN, 30 * SECOND, start + asked);
            assert_eq!(along(&again, asked), along(&weather, asked), "at {asked:?}");
            assert_eq!(
                again.blend(start + 30 * SECOND),
                None,
                "it ends when it would have"
            );
        }
        // Asked for at once, it is at once; and once over, the weather simply holds.
        let mut now = weather;
        now.change_to(RAIN, Duration::ZERO, start + 10 * SECOND);
        assert_eq!(now.blend(start + 10 * SECOND), None);
        let mut after = weather;
        after.change_to(RAIN, 30 * SECOND, start + 40 * SECOND);
        assert_eq!(after.blend(start + 40 * SECOND), None);
    }

    #[test]
    fn some_changes_are_at_once() {
        let start = Instant::now();
        for (from, to, over) in [
            (CLEAR, RAIN, Duration::ZERO),
            (0, RAIN, 30 * SECOND),
            (CLEAR, 0, 30 * SECOND),
            (CLEAR, CLEAR, 30 * SECOND),
        ] {
            let mut weather = Weather::holding(from);
            weather.change_to(to, over, start);
            assert_eq!((weather.key, weather.blend(start)), (to, None));
        }
        // No change takes longer than the protocol allows.
        let mut weather = Weather::holding(CLEAR);
        weather.change_to(RAIN, 3600 * SECOND, start);
        assert_eq!(weather.blend(start).unwrap().duration_ms, MAX_BLEND_MS);
    }
}

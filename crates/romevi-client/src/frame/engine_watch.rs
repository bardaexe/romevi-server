// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game's engine has queued, watched from the frame: how many entities the game still
//! has to create (sampled once a second, told when a set fills past half and when it empties
//! again), and what the engine's crash guards dropped (told once a minute when it grew).
//!
//! Telemetry has no record for these, and the wire gets no new field for them: the log holds
//! them, with each set's peak.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::entities::pending::Pending;
use romevi_game::guards::engine::Dropped;

/// How often the sets are read.
const SAMPLE_EVERY: Duration = Duration::from_secs(1);
/// How often the guards' drops are looked at.
const DROPS_EVERY: Duration = Duration::from_secs(60);

/// What the watch has seen.
#[derive(Default)]
pub(crate) struct Watch {
    sampled: Option<Instant>,
    /// Per set (objects, peds, vehicles): the highest count seen, and whether it is past half.
    peaks: [u32; 3],
    full: [bool; 3],
    drops_looked: Option<Instant>,
    drops_told: Dropped,
}

impl Watch {
    /// One frame at `now`: the sets read through `sets` when a second has passed, the drops
    /// through `dropped` when a minute has; the lines to log.
    pub(crate) fn step(
        &mut self,
        now: Instant,
        sets: impl FnOnce() -> Option<[Pending; 3]>,
        dropped: impl FnOnce() -> Dropped,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        if due(self.sampled, now, SAMPLE_EVERY) {
            self.sampled = Some(now);
            if let Some(sets) = sets() {
                lines.extend(
                    sets.iter()
                        .zip(0..)
                        .filter_map(|(set, at)| self.set(at, set)),
                );
            }
        }
        if due(self.drops_looked, now, DROPS_EVERY) {
            self.drops_looked = Some(now);
            let now_dropped = dropped();
            if now_dropped != self.drops_told {
                self.drops_told = now_dropped;
                lines.push(format!(
                    "crash guards: {} game commands dropped by a full command queue, {} creations dropped by a full creation set, since the game started",
                    now_dropped.commands, now_dropped.creations
                ));
            }
        }
        lines
    }

    /// One set read: a line when it passes half its room, and when it falls back under a
    /// quarter.
    fn set(&mut self, at: usize, set: &Pending) -> Option<String> {
        self.peaks[at] = self.peaks[at].max(set.count);
        let name = set.kind.name();
        if !self.full[at] && set.count > set.capacity / 2 {
            self.full[at] = true;
            return Some(format!(
                "creation: {} {name} wait to be created (limit {})",
                set.count, set.capacity
            ));
        }
        if self.full[at] && set.count < set.capacity / 4 {
            self.full[at] = false;
            return Some(format!(
                "creation: {} {name} wait to be created again (peak {} of {})",
                set.count, self.peaks[at], set.capacity
            ));
        }
        None
    }
}

/// Whether `every` has passed since `last` (at once when never).
fn due(last: Option<Instant>, now: Instant, every: Duration) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= every)
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

/// The frame's watch of the engine, read from `image`.
pub(super) fn tick(image: &romevi_game::image::Image) {
    let Ok(mut watch) = WATCH.lock() else {
        return;
    };
    let lines = watch.get_or_insert_with(Watch::default).step(
        Instant::now(),
        || romevi_game::entities::pending::pending(image),
        romevi_game::guards::engine::dropped,
    );
    for line in lines {
        tracing::warn!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_game::entities::pending::Kind;

    fn sets(vehicles: u32) -> Option<[Pending; 3]> {
        let set = |kind, count| Pending {
            kind,
            count,
            capacity: 100,
        };
        Some([
            set(Kind::Objects, 0),
            set(Kind::Peds, 0),
            set(Kind::Vehicles, vehicles),
        ])
    }

    #[test]
    fn a_set_is_told_past_half_and_again_under_a_quarter_with_its_peak() {
        let start = Instant::now();
        let mut watch = Watch::default();
        let none = Dropped::default;
        assert!(watch.step(start, || sets(10), none).is_empty());
        let second = |n: u64| start + Duration::from_secs(n);
        let past = watch.step(second(1), || sets(51), none);
        assert_eq!(
            past,
            ["creation: 51 vehicles wait to be created (limit 100)"]
        );
        assert!(
            watch.step(second(2), || sets(90), none).is_empty(),
            "told once"
        );
        assert!(watch.step(second(3), || sets(30), none).is_empty());
        let back = watch.step(second(4), || sets(20), none);
        assert_eq!(
            back,
            ["creation: 20 vehicles wait to be created again (peak 90 of 100)"]
        );
        assert!(
            watch
                .step(second(4), || panic!("read once a second"), none)
                .is_empty(),
            "not read again within the second"
        );
    }

    #[test]
    fn drops_are_told_once_a_minute_when_they_grew() {
        let start = Instant::now();
        let mut watch = Watch::default();
        let dropped = |commands| {
            move || Dropped {
                commands,
                creations: 0,
            }
        };
        assert!(watch.step(start, || None, dropped(0)).is_empty());
        let minute = start + DROPS_EVERY;
        let told = watch.step(minute, || None, dropped(3));
        assert_eq!(told.len(), 1);
        assert!(told[0].starts_with("crash guards: 3 game commands dropped"));
        assert!(
            watch
                .step(minute + DROPS_EVERY, || None, dropped(3))
                .is_empty()
        );
    }
}

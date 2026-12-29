// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the anti-cheat is told of the players' samples: one every [`SPACING`] of a player it sees in
//! full, however often their game sends, some of the others', and once a second how their connection does and what their game says of
//! the entities it simulates. No sample is judged here.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use romevi_guard_api::Fact;
use romevi_session::Transform;
use romevi_session::datagram::{Pace, SPACING, TAKEN_EARLY};
use romevi_session::entity::{EntityId, Report};

/// The most players who are all seen in full; with more, only those the anti-cheat asks for.
const ALL_IN_FULL: usize = 256;
/// The least time between two samples told of a player not seen in full.
const DIGEST_EVERY: Duration = Duration::from_millis(200);
/// How often the connection and the entities are told.
const SUMMARY_EVERY: Duration = Duration::from_secs(1);

/// A sample as the server took it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub(crate) now: Instant,
    pub(crate) sequence: u32,
    /// None from a player with no body in the world.
    pub(crate) pose: Option<Transform>,
    /// The server stored it.
    pub(crate) taken: bool,
    /// The health the server keeps.
    pub(crate) kept_health: f32,
}

/// What a game said of an entity last.
#[derive(Clone, Copy)]
struct Latest {
    at: [f32; 3],
    health: f32,
    when: Instant,
}

/// What came in since the last summary.
#[derive(Default)]
struct Summary {
    samples: u32,
    missed: u32,
    longest_gap: Duration,
    entities: HashSet<EntityId>,
    longest_step: f32,
    greatest_speed: f32,
    raised: u32,
    lowered: u32,
}

#[derive(Default)]
struct Seat {
    last: Option<(Instant, u32)>,
    /// Whether the last one was not taken.
    refused: bool,
    told: Option<Instant>,
    /// When the next of one seen in full is due.
    pace: Option<Pace>,
    summarised: Option<Instant>,
    summary: Summary,
    bodies: HashMap<EntityId, Latest>,
    shown: BTreeSet<u64>,
}

#[derive(Default)]
pub(crate) struct Samples {
    seats: BTreeMap<u64, Seat>,
    /// The players the anti-cheat asked to see in full.
    watched: BTreeSet<u64>,
}

fn milliseconds(time: Duration) -> u32 {
    u32::try_from(time.as_millis()).unwrap_or(u32::MAX)
}

fn length([x, y, z]: [f32; 3]) -> f32 {
    (x * x + y * y + z * z).sqrt()
}

impl Samples {
    fn in_full(&self, player: u64) -> bool {
        self.seats.len() <= ALL_IN_FULL || self.watched.contains(&player)
    }

    /// The anti-cheat wants to see `player` in full, or no longer.
    pub(crate) fn watch(&mut self, player: u64, full: bool) {
        if full {
            self.watched.insert(player);
        } else {
            self.watched.remove(&player);
        }
    }

    /// `player`'s game sent `sample`, with `reports` of the entities it simulates: what to tell.
    pub(crate) fn sample(&mut self, player: u64, sample: Sample, reports: &[Report]) -> Vec<Fact> {
        self.seats.entry(player).or_default();
        let full = self.in_full(player);
        let Some(seat) = self.seats.get_mut(&player) else {
            return Vec::new();
        };
        let gap = seat.arrived(&sample);
        let refused_before = std::mem::replace(&mut seat.refused, !sample.taken);
        let first_refused = !sample.taken && !refused_before;
        for report in reports {
            seat.reported(report, sample.now);
        }
        let due = seat
            .told
            .is_none_or(|told| sample.now.duration_since(told) >= DIGEST_EVERY);
        let every = full || !sample.taken;
        // Between two that are told: those left out are part of the way.
        let gap = match seat.told {
            Some(told) if every => sample.now.duration_since(told).max(gap),
            _ => gap,
        };
        let mut facts = Vec::new();
        // The first that was not taken is always told, and those after it as the full ones are.
        let tells = |seat: &mut Seat| first_refused || every && seat.paced(sample.now) || due;
        if let Some(pose) = sample.pose.filter(|_| tells(seat)) {
            seat.told = Some(sample.now);
            facts.push(told(pose, &sample, gap));
        }
        facts.extend(seat.simulated(sample.now));
        facts
    }

    /// Once a second: how `player`'s connection does, with its round trip as `round_trip` reads
    /// it. Asked after each sample.
    pub(crate) fn link(
        &mut self,
        player: u64,
        now: Instant,
        round_trip: impl FnOnce() -> Option<Duration>,
    ) -> Option<Fact> {
        let seat = self.seats.get_mut(&player)?;
        let since = *seat.summarised.get_or_insert(now);
        if now.duration_since(since) < SUMMARY_EVERY {
            return None;
        }
        seat.summarised = Some(now);
        let summary = &mut seat.summary;
        let link = Fact::Link {
            round_trip_ms: round_trip().map_or(0, milliseconds),
            longest_gap_ms: milliseconds(summary.longest_gap),
            samples: summary.samples,
            missed: summary.missed,
        };
        summary.samples = 0;
        summary.missed = 0;
        summary.longest_gap = Duration::ZERO;
        Some(link)
    }

    /// `player` is shown the players `shown` now: whom that adds and whom it leaves out, for one
    /// seen in full.
    pub(crate) fn shown(&mut self, player: u64, shown: impl Iterator<Item = u64>) -> Vec<Fact> {
        if !self.in_full(player) {
            return Vec::new();
        }
        let Some(seat) = self.seats.get_mut(&player) else {
            return Vec::new();
        };
        let now: BTreeSet<u64> = shown.collect();
        let change = |target: &u64, shown| Fact::Shown {
            target: *target,
            shown,
        };
        let gone = seat.shown.difference(&now).map(|id| change(id, false));
        let come = now.difference(&seat.shown).map(|id| change(id, true));
        let facts = gone.chain(come).collect();
        seat.shown = now;
        facts
    }

    /// `player` left for good.
    pub(crate) fn left(&mut self, player: u64) {
        self.seats.remove(&player);
        self.watched.remove(&player);
    }

    /// A new listener knows nothing yet: everything is told afresh, and nobody is watched.
    pub(crate) fn restart(&mut self) {
        *self = Self::default();
    }
}

impl Seat {
    /// Whether one more in full is due at `now`: one every [`SPACING`] on average, a little early
    /// as the line brings them.
    fn paced(&mut self, now: Instant) -> bool {
        let pace = self.pace.get_or_insert_with(|| Pace::new(now));
        let due = pace.allows(now, TAKEN_EARLY);
        if due {
            pace.went(now, SPACING);
        }
        due
    }

    /// A sample came: how long after the one before.
    fn arrived(&mut self, sample: &Sample) -> Duration {
        let (gap, missed) = self.last.map_or((Duration::ZERO, 0), |(when, sequence)| {
            // Samples are taken in the order of their numbers.
            let ahead = sample.sequence.wrapping_sub(sequence);
            (sample.now.duration_since(when), ahead.saturating_sub(1))
        });
        self.last = Some((sample.now, sample.sequence));
        self.summary.samples += 1;
        self.summary.missed = self.summary.missed.saturating_add(missed);
        self.summary.longest_gap = self.summary.longest_gap.max(gap);
        gap
    }

    fn reported(&mut self, report: &Report, now: Instant) {
        let Ok(body) = report.body.unpack() else {
            return;
        };
        let summary = &mut self.summary;
        summary.entities.insert(report.id);
        summary.greatest_speed = summary.greatest_speed.max(length(body.velocity));
        let latest = Latest {
            at: body.position,
            health: body.engine,
            when: now,
        };
        let Some(before) = self.bodies.insert(report.id, latest) else {
            return;
        };
        let step = length(std::array::from_fn(|axis| {
            latest.at[axis] - before.at[axis]
        }));
        summary.longest_step = summary.longest_step.max(step);
        summary.raised += u32::from(latest.health > before.health);
        summary.lowered += u32::from(latest.health < before.health);
    }

    /// What the game said of its entities, when a summary is due.
    fn simulated(&mut self, now: Instant) -> Option<Fact> {
        let due = self
            .summarised
            .is_some_and(|since| now.duration_since(since) >= SUMMARY_EVERY);
        if !due || self.summary.entities.is_empty() {
            return None;
        }
        let summary = std::mem::take(&mut self.summary.entities);
        let fact = Fact::Simulated {
            entities: u32::try_from(summary.len()).unwrap_or(u32::MAX),
            longest_step: std::mem::take(&mut self.summary.longest_step),
            greatest_speed: std::mem::take(&mut self.summary.greatest_speed),
            raised: std::mem::take(&mut self.summary.raised),
            lowered: std::mem::take(&mut self.summary.lowered),
        };
        // Those it says nothing of any more are another game's by now, or gone.
        self.bodies
            .retain(|_, body| now.duration_since(body.when) < 2 * SUMMARY_EVERY);
        Some(fact)
    }
}

fn told(pose: Transform, sample: &Sample, gap: Duration) -> Fact {
    let combat = pose.combat().unwrap_or_default();
    Fact::Pose {
        taken: sample.taken,
        gap_ms: milliseconds(gap),
        at: pose.position(),
        heading: pose.heading(),
        velocity: pose.action().velocity,
        flags: u32::from(pose.action().flags),
        weapon: combat.weapon,
        health: combat.health,
        max_health: combat.max_health,
        kept_health: sample.kept_health,
        aim: combat.aim,
        vehicle: pose.ride().map(|ride| ride.model),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::entity::{Body, ENTITY_BASE, PackedBody};

    /// How often a game sends.
    const TICK: Duration = Duration::from_millis(50);

    fn sample(start: Instant, sequence: u32, taken: bool) -> Sample {
        Sample {
            now: start + TICK * sequence,
            sequence,
            pose: Transform::new([1.0, 2.0, 3.0], 0.0).ok(),
            taken,
            kept_health: 200.0,
        }
    }

    fn poses(facts: &[Fact]) -> usize {
        let pose = |fact: &&Fact| matches!(fact, Fact::Pose { .. });
        facts.iter().filter(pose).count()
    }

    #[test]
    fn a_full_server_tells_fewer_samples_but_every_refused_one() {
        let start = Instant::now();
        let mut samples = Samples::default();
        for player in 0..=ALL_IN_FULL as u64 {
            samples.sample(player, sample(start, 0, true), &[]);
        }
        samples.watch(2, true);
        let mut told = [0; 3];
        for sequence in 1..=8 {
            let refused = sample(start, sequence, false);
            told[0] += poses(&samples.sample(0, sample(start, sequence, true), &[]));
            told[1] += poses(&samples.sample(1, refused, &[]));
            told[2] += poses(&samples.sample(2, sample(start, sequence, true), &[]));
        }
        assert_eq!(told, [2, 8, 8]);
        samples.left(9);
        assert_eq!(poses(&samples.sample(0, sample(start, 9, true), &[])), 1);
    }

    #[test]
    fn a_game_that_sends_twice_as_often_is_told_as_often_with_the_time_between() {
        let start = Instant::now();
        let mut samples = Samples::default();
        let mut gaps = Vec::new();
        for sequence in 0..400 {
            let sample = Sample {
                now: start + TICK / 2 * sequence,
                ..sample(start, sequence, sequence != 301)
            };
            let facts = samples.sample(1, sample, &[]);
            gaps.extend(facts.iter().filter_map(|fact| match fact {
                Fact::Pose { gap_ms, taken, .. } => Some((*gap_ms, *taken)),
                _ => None,
            }));
        }
        // Ten seconds: 20 a second, the few taken early, and the one that was refused.
        assert!((200..=205).contains(&gaps.len()), "{}", gaps.len());
        assert_eq!(gaps.iter().filter(|(_, taken)| !taken).count(), 1);
        // Together they are the whole time, but for a last one left out.
        let told: u32 = gaps.iter().map(|(gap, _)| gap).sum();
        assert!(told >= 398 * 25, "{told}");
    }

    #[test]
    fn the_connection_is_told_once_a_second_with_what_got_lost() {
        let start = Instant::now();
        let mut samples = Samples::default();
        let mut told = Vec::new();
        // Numbers 5 to 7 never came.
        for sequence in (0..=20).filter(|sequence| !(5..8).contains(sequence)) {
            let sample = sample(start, sequence, true);
            samples.sample(1, sample, &[]);
            told.extend(samples.link(1, sample.now, || Some(Duration::from_millis(30))));
        }
        assert_eq!(
            told,
            [Fact::Link {
                round_trip_ms: 30,
                longest_gap_ms: 200,
                samples: 18,
                missed: 3,
            }]
        );
    }

    #[test]
    fn what_a_game_says_of_its_entities_is_summed_up() {
        let start = Instant::now();
        let mut samples = Samples::default();
        let report = |x: f32, health: f32| Report {
            id: EntityId::new(ENTITY_BASE.into()).unwrap(),
            generation: 1,
            body: PackedBody::pack(&Body {
                velocity: [3.0, 4.0, 0.0],
                engine: health,
                ..Body::at([x, 0.0, 0.0], 0.0)
            })
            .unwrap(),
        };
        let mut told = Vec::new();
        for (sequence, report) in [(0, report(0.0, 900.0)), (20, report(7.0, 800.0))] {
            let sample = sample(start, sequence, true);
            told.extend(samples.sample(1, sample, &[report]));
            samples.link(1, sample.now, || None);
        }
        let simulated = Fact::Simulated {
            entities: 1,
            longest_step: 7.0,
            greatest_speed: 5.0,
            raised: 0,
            lowered: 1,
        };
        assert_eq!(told.last(), Some(&simulated));
    }

    #[test]
    fn who_comes_into_view_and_who_goes_is_told_once() {
        let mut samples = Samples::default();
        samples.sample(1, sample(Instant::now(), 0, true), &[]);
        assert_eq!(samples.shown(1, [2, 3].into_iter()).len(), 2);
        assert!(samples.shown(1, [2, 3].into_iter()).is_empty());
        let change = |target, shown| Fact::Shown { target, shown };
        assert_eq!(
            samples.shown(1, [3, 4].into_iter()),
            [change(2, false), change(4, true)]
        );
        samples.restart();
        assert!(
            samples.shown(1, [3].into_iter()).is_empty(),
            "no sample yet"
        );
    }
}

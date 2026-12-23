// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What set off an explosion or a fire a game reports: near its player anything may have, and
//! farther away something of theirs the server knows of.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use super::book::{Book, Flight};
use super::{CLAIM_REACH, FLIGHT_SLACK, MIN_FLIGHT_SPEED, distance};
use crate::config::{Setting, Takes, Value, place};
use crate::world::checks::Check;
use crate::world::fights::Rays;

/// The settings of the blasts games report.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        CHECK,
        place("combat", "blast_claim_check"),
        Check::TAKES,
        Value::Word("log"),
        module_path!(),
    ),
    Setting::live(
        "blast_claim_reach",
        place("combat", "blast_claim_reach"),
        Takes::Whole(0, CLAIM_REACH as u64, " metres"),
        Value::Whole(DEFAULT_REACH),
        module_path!(),
    ),
    Setting::live(
        "blast_claims_per_minute",
        place("combat", "blast_claims_per_minute"),
        Takes::Whole(0, MAX_PER_MINUTE, " explosions and fires"),
        Value::Whole(DEFAULT_PER_MINUTE),
        module_path!(),
    ),
];

/// The setting that says what a claim without a cause gets.
pub(crate) const CHECK: &str = "blast_claim_check";
/// How near its player a blast needs no cause, in metres, unless the owner sets
/// `blast_claim_reach`.
pub(crate) const DEFAULT_REACH: u64 = 150;
/// Explosions and fires a game may report in a minute, unless the owner sets
/// `blast_claims_per_minute`; and the most that setting takes (20 a second is the limit of all
/// claims anyway).
pub(crate) const DEFAULT_PER_MINUTE: u64 = 120;
const MAX_PER_MINUTE: u64 = 1200;
/// A blast this near the line of a shot is that shot's.
const SHOT_REACH: f32 = 5.0;
/// A vehicle's blast is this near where the server has the vehicle (it may be fast).
const VEHICLE_REACH: f32 = 30.0;
/// A blast this near one before it, and this soon after, was set off by it. A game does not
/// report what goes off or burns closer than 10 m to a blast it has (`romevi-client`'s
/// `SPREAD_REACH`), and this is well beyond that.
const AFTERMATH_REACH: f32 = 30.0;
const AFTERMATH_LIFE: Duration = Duration::from_secs(20);
/// Blasts kept for what they set off; the oldest goes first.
const TRACES: usize = 128;
const MINUTE: Duration = Duration::from_secs(60);

/// The owner's settings of the blasts games report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClaimRules {
    /// What a claim without a cause, or past the minute's number, gets.
    pub(crate) check: Check,
    /// How near its player a blast needs no cause, in metres.
    pub(crate) reach: f32,
    /// Explosions and fires a game may report in a minute; 0 for no limit.
    pub(crate) per_minute: u32,
}

impl Default for ClaimRules {
    fn default() -> Self {
        Self {
            check: Check::default(),
            reach: DEFAULT_REACH as f32,
            per_minute: DEFAULT_PER_MINUTE as u32,
        }
    }
}

/// What set off a blast a game reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// The claimer's own projectile ended there.
    Projectile,
    /// A shared vehicle the claimer's game simulates.
    Vehicle,
    /// One of the claimer's latest shots passed there.
    Shot,
    /// It is near the claimer: anything around them.
    Near,
    /// A blast before it, near there.
    Aftermath,
}

/// A blast whose cause is looked for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reported<'a> {
    pub(crate) at: [f32; 3],
    pub(crate) bucket: u32,
    /// Where the claimer is.
    pub(crate) place: [f32; 3],
    /// It ends a launch of the claimer's the server has.
    pub(crate) detonation: bool,
    /// Where the vehicle it names is, which the claimer's game simulates.
    pub(crate) vehicle: Option<[f32; 3]>,
    /// The claimer's latest shots.
    pub(crate) rays: &'a Rays,
}

/// A blast the server took, for what it sets off.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Trace {
    at: [f32; 3],
    bucket: u32,
    when: Instant,
}

/// The blasts of the last [`AFTERMATH_LIFE`], the newest last.
#[derive(Debug, Default)]
pub(super) struct Traces(VecDeque<Trace>);

impl Traces {
    fn push(&mut self, trace: Trace) {
        if self.0.len() == TRACES {
            self.0.pop_front();
        }
        self.0.push_back(trace);
    }

    fn near(&self, at: [f32; 3], bucket: u32, now: Instant) -> bool {
        self.0.iter().any(|trace| {
            trace.bucket == bucket
                && now.saturating_duration_since(trace.when) < AFTERMATH_LIFE
                && distance(trace.at, at) <= AFTERMATH_REACH
        })
    }
}

impl Flight {
    /// Whether the projectile could be at `at` by `now`.
    pub(super) fn reaches(&self, at: [f32; 3], now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.launched).as_secs_f32();
        let speed = distance(self.velocity, [0.0; 3]).max(MIN_FLIGHT_SPEED);
        distance(at, self.at) <= speed * (elapsed + 1.0) + FLIGHT_SLACK
    }
}

impl Book {
    /// What set off `blast`, as far as the server knows; none when nothing it knows of did.
    pub(crate) fn cause(&self, blast: &Reported, reach: f32, now: Instant) -> Option<Cause> {
        if blast.detonation {
            Some(Cause::Projectile)
        } else if blast
            .vehicle
            .is_some_and(|place| distance(place, blast.at) <= VEHICLE_REACH)
        {
            Some(Cause::Vehicle)
        } else if distance(blast.place, blast.at) <= reach {
            Some(Cause::Near)
        } else if blast.rays.passed(blast.at, SHOT_REACH, now) {
            Some(Cause::Shot)
        } else if self.traces.near(blast.at, blast.bucket, now) {
            Some(Cause::Aftermath)
        } else {
            None
        }
    }

    /// Keep a blast the server took for what it sets off.
    pub(crate) fn trace(&mut self, at: [f32; 3], bucket: u32, now: Instant) {
        self.traces.push(Trace {
            at,
            bucket,
            when: now,
        });
    }

    /// Count an explosion or a fire `player`'s game reported: false past `per_minute` in the
    /// current minute (0: no limit).
    pub(crate) fn within_minute(
        &mut self,
        player: PlayerId,
        per_minute: u32,
        now: Instant,
    ) -> bool {
        let (since, count) = self.minutes.entry(player).or_insert((now, 0));
        if now.saturating_duration_since(*since) >= MINUTE {
            (*since, *count) = (now, 0);
        }
        *count = count.saturating_add(1);
        per_minute == 0 || *count <= per_minute
    }
}

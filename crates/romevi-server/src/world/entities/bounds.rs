// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How far a report may move an entity, how near its player it is, and how a vehicle's health
//! may rise: the bounds of [`Registry::report_within`](super::Registry::report_within).
//!
//! A report the owner's rules refuse is not stored, so the others keep seeing the entity as it
//! was; the game that made it is never corrected. A game whose reports of an entity are refused
//! [`STRIKES`] times in a row no longer simulates it: another game near it does.
use std::fmt;
use std::time::{Duration, Instant};

use romevi_session::entity::PackedBody;

use super::{Entity, RELEVANT_RADIUS, distance};
use crate::config::{Setting, Takes, Value, choice, place};
use crate::world::checks::Check;
use crate::world::motion::{HEIGHT, MAX_SPEED};

/// The setting that says what a report outside the bounds gets, and too many lost entities.
pub(crate) const REPORT_CHECK: &str = "entity_report_check";
/// The setting that says whether a game may repair a vehicle it simulates.
pub(crate) const REPAIR: &str = "vehicle_repair_from_game";
const REPAIR_WORDS: &[&str] = &["on", "log", "off"];

/// The settings of what games report of the entities they simulate.
pub(crate) const REPORT_SETTINGS: &[Setting] = &[
    Setting::live(
        REPORT_CHECK,
        place("world", "entity_report_check"),
        Check::TAKES,
        Value::Word("log"),
        module_path!(),
    ),
    Setting::live(
        REPAIR,
        place("world", "vehicle_repair_from_game"),
        Takes::Choice(REPAIR_WORDS),
        Value::Word("log"),
        module_path!(),
    ),
];

/// The longest time between two reports that earns an entity distance.
const LONGEST_GAP: Duration = Duration::from_secs(3);
/// Time given beyond the one between two reports: they travel unevenly.
const UNEVEN: Duration = Duration::from_millis(250);
/// An entity this near its simulating player's own place moved with them, whatever its last
/// place was (they drive it, or were moved in it).
const WITH_PLAYER: f32 = 25.0;
/// Reports in a row outside the bounds after which the entity goes to another game. A player
/// who was just moved away reports what they left for a sync or two, until it is handed over.
pub(crate) const STRIKES: u8 = 3;
/// A health that rose by no more than this only read differently.
const HEALTH_ROUNDING: i32 = 1;

/// The owner's rules of what a game may report of the entities it simulates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ReportRules {
    /// What a report that moves an entity too far, or one too far from its player, gets.
    pub(crate) place: Check,
    /// What a rise of a vehicle's health gets.
    pub(crate) repair: Check,
}

/// What `vehicle_repair_from_game` set to `word` does with a rise of a vehicle's health.
pub(crate) fn repair_check(word: &str) -> Option<Check> {
    match choice(REPAIR_WORDS, word)? {
        "on" => Some(Check::Off),
        "log" => Some(Check::Log),
        _ => Some(Check::Refuse),
    }
}

/// When a report came, where its game's player is, and the owner's rules.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Receipt {
    pub(crate) now: Instant,
    /// The simulating player's last accepted place, when they have one.
    pub(crate) player: Option<[f32; 3]>,
    pub(crate) rules: ReportRules,
}

/// What was outside the bounds in a report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Outside {
    /// It moved the entity this many metres, too far since the last report.
    Step(f32),
    /// The entity was this many metres from the player whose game reported it.
    Reach(f32),
    /// It raised a vehicle's engine and body health from the first to the second.
    Repair((i16, u16), (i16, u16)),
}

impl fmt::Display for Outside {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Step(metres) => write!(out, "moved {metres:.0} m since its last report"),
            Self::Reach(metres) => write!(out, "reported from {metres:.0} m away"),
            Self::Repair(from, to) => write!(
                out,
                "engine health {} to {}, body health {} to {}",
                from.0, to.0, from.1, to.1
            ),
        }
    }
}

/// What became of a report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Reported {
    /// The entity is as it says.
    pub(crate) taken: bool,
    /// What the rules say of its place.
    pub(crate) place: Option<Outside>,
    /// What the rules say of its health.
    pub(crate) repair: Option<Outside>,
    /// The entity goes to another game: refused [`STRIKES`] times in a row.
    pub(crate) hand_over: bool,
    /// A ped is out of its seat in the game that simulates it.
    pub(crate) unseated: bool,
}

/// How an entity was reported lately, for the bounds.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Track {
    /// When its place was last taken from its simulator; none since a hand-over or the server's
    /// own word.
    moved: Option<Instant>,
    /// Reports in a row outside the bounds.
    strikes: u8,
    /// The engine and body health the server last gave it, until a report reaches each: its
    /// simulating game may still have less.
    granted: (Option<i16>, Option<u16>),
}

impl Track {
    /// A new simulator, or a new state by the server's word: what was measured no longer counts.
    pub(super) fn restart(&mut self) {
        (self.moved, self.strikes) = (None, 0);
    }

    /// The server's word changes the entity's health from `from` to `to`: a rise is one its
    /// simulator will report.
    pub(super) fn grant(&mut self, from: &PackedBody, to: &PackedBody) {
        if to.engine > from.engine {
            self.granted.0 = Some(to.engine);
        }
        if to.body > from.body {
            self.granted.1 = Some(to.body);
        }
    }
}

/// Whether a body is one the server ever keeps: numbers, on the map and between its heights.
pub(super) fn possible(body: &PackedBody) -> bool {
    body.unpack().is_ok() && HEIGHT.contains(&body.position()[2])
}

impl Entity {
    /// Whether a report of this entity at `body` is within the bounds of place. A step beyond
    /// them is said at once; a place too far from its player after [`STRIKES`] in a row.
    pub(super) fn judge_place(&mut self, body: &PackedBody, receipt: &Receipt) -> Reported {
        let taken = Reported {
            taken: true,
            ..Reported::default()
        };
        if receipt.rules.place == Check::Off {
            return taken;
        }
        let Some(outside) = self.outside(body, receipt) else {
            self.track.strikes = 0;
            return taken;
        };
        self.track.strikes = self.track.strikes.saturating_add(1);
        let often = self.track.strikes >= STRIKES;
        let refused = receipt.rules.place == Check::Refuse;
        Reported {
            taken: !refused,
            place: (often || matches!(outside, Outside::Step(_))).then_some(outside),
            repair: None,
            hand_over: refused && often,
            unseated: false,
        }
    }

    /// Which bound of place a report at `body` is outside of.
    fn outside(&self, body: &PackedBody, receipt: &Receipt) -> Option<Outside> {
        let away = receipt
            .player
            .map(|player| distance(player, body.position()));
        if away.is_some_and(|away| away <= WITH_PLAYER) {
            return None;
        }
        if let Some(away) = away.filter(|away| *away > RELEVANT_RADIUS) {
            return Some(Outside::Reach(away));
        }
        let gap = self.track.moved.map_or(LONGEST_GAP, |then| {
            receipt.now.saturating_duration_since(then).min(LONGEST_GAP)
        });
        let step = distance(self.position(), body.position());
        let fastest = MAX_SPEED * self.detail.vehicle_detail().handling.faster();
        (step > fastest * (gap + UNEVEN).as_secs_f32()).then_some(Outside::Step(step))
    }

    /// A vehicle's health in a report, `body`, under the rule of repairs: a rise beyond what the
    /// server gave it is said, and not stored when refused.
    pub(super) fn judge_repair(&mut self, body: &mut PackedBody, check: Check) -> Option<Outside> {
        if check == Check::Off {
            return None;
        }
        let kept = (self.body.engine, self.body.body);
        let granted = self.track.granted;
        let most = (
            granted.0.map_or(kept.0, |engine| engine.max(kept.0)),
            granted.1.map_or(kept.1, |body| body.max(kept.1)),
        );
        let said = (body.engine, body.body);
        let rose = i32::from(said.0) - i32::from(most.0) > HEALTH_ROUNDING
            || i32::from(said.1) - i32::from(most.1) > HEALTH_ROUNDING;
        if check == Check::Refuse {
            (body.engine, body.body) = (said.0.min(most.0), said.1.min(most.1));
        }
        self.track.granted = (
            granted.0.filter(|engine| said.0 < *engine),
            granted.1.filter(|body| said.1 < *body),
        );
        rose.then_some(Outside::Repair(kept, said))
    }

    /// The entity's place was taken from its simulator's report at `now`.
    pub(super) fn reported_at(&mut self, now: Instant) {
        self.track.moved = Some(now);
    }
}

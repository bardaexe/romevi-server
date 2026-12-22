// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One viewer's pairs: each target's verdict, when it was last in sight and when it is due
//! again, and the ray budget a view spends.
//!
//! Each view judges the cheap tests of every target, then runs the rays of the pairs that are
//! due, most overdue and nearest first, until `visibility_rays` are spent. A pair not reached
//! keeps its verdict; one overdue by more than the look-ahead is shown. A pair where neither end
//! moved more than [`STILL`] in the same scene keeps its verdict without a ray: crowds mostly
//! stand. Shown by a ray, a pair is due again when two thirds of the hold have passed; hidden, in
//! a third of the look-ahead.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use super::marks::Mark;
use super::points::{Body, Eye, distance};
use super::verdict::{Rays, by_rays};
use super::{Marks, Reason, STILL, Scene, Settings, Subject};

/// The share of the hold after which a shown pair is checked again: two thirds.
const SHOWN_AGAIN: (u32, u32) = (2, 3);
/// The share of the look-ahead after which a hidden pair is checked again: a third.
const HIDDEN_AGAIN: u32 = 3;
/// The epoch of a pair no rays judged yet: no scene has it, so its rays run as soon as a cheap
/// test stops showing it.
const UNJUDGED: u64 = u64::MAX;

/// A target as a view hands it over.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Target {
    pub(crate) subject: Subject,
    pub(crate) body: Body,
    /// What the viewer simulates, sits in or is attached to.
    pub(crate) own: bool,
    /// How far it is heard now, in metres; none when it is quiet.
    pub(crate) loud: Option<f32>,
}

/// What a view is judged with: the scene, the marks and the settings.
#[derive(Clone, Copy)]
pub(crate) struct Lens<'a> {
    pub(crate) viewer: PlayerId,
    pub(crate) scene: &'a Scene,
    pub(crate) marks: &'a Marks,
    pub(crate) settings: &'a Settings,
}

impl Lens<'_> {
    /// Whether nothing can hide anything: `visibility off` or an empty scene, and no resource
    /// made anything never shown. A view is then exactly today's.
    pub(crate) fn hides_nothing(&self) -> bool {
        (!self.settings.on || self.scene.is_empty()) && !self.marks.hides()
    }

    /// Whether cover may hide: `visibility on` and something in the scene.
    fn covers(&self) -> bool {
        self.settings.on && !self.scene.is_empty()
    }
}

/// One pair's state.
#[derive(Clone, Copy, Debug)]
struct Pair {
    reason: Reason,
    /// When it was last in sight.
    clear_at: Option<Instant>,
    due: Instant,
    /// Where both ends were and the scene's epoch when the rays last ran.
    eye_at: [f32; 3],
    target_at: [f32; 3],
    epoch: u64,
}

/// What the last view cost and found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Spent {
    pub(crate) rays: u32,
    pub(crate) shown: u32,
    pub(crate) hidden: u32,
    /// The budget ran out before every due pair was checked.
    pub(crate) capped: bool,
}

/// A viewer's pairs.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pairs {
    pairs: BTreeMap<Subject, Pair>,
    /// The last verdict of each target, for `visibility why` and `player:CanSee`.
    last: BTreeMap<Subject, Reason>,
    spent: Spent,
}

impl Pairs {
    /// Judge `targets` from `eye` at `now`; `couples` are (player, vehicle) pairs where the
    /// player sits: each is shown when the other is. Every target's reason.
    pub(crate) fn judge(
        &mut self,
        eye: &Eye,
        targets: &[Target],
        couples: &[(Subject, Subject)],
        (lens, now): (Lens, Instant),
    ) -> &BTreeMap<Subject, Reason> {
        let mut reasons = BTreeMap::new();
        let mut due = Vec::new();
        for (index, target) in targets.iter().enumerate() {
            if let Some(reason) = self.cheap(eye, target, lens, now) {
                reasons.insert(target.subject, reason);
                continue;
            }
            match self.waiting(eye, target, lens.scene.epoch(), (lens.settings, now)) {
                Some(reason) => {
                    reasons.insert(target.subject, reason);
                }
                None => due.push(index),
            }
        }
        let spent = self.run_due(eye, (targets, due), lens, now, &mut reasons);
        couple(&mut reasons, couples);
        self.pairs
            .retain(|subject, _| reasons.contains_key(subject));
        self.spent = Spent {
            shown: reasons.values().filter(|reason| reason.shown()).count() as u32,
            hidden: reasons.values().filter(|reason| !reason.shown()).count() as u32,
            ..spent
        };
        self.last = reasons;
        &self.last
    }

    /// The tests without rays: own, marked, open, near, heard. A target they show counts as in sight
    /// now, so the hold runs on after them.
    fn cheap(&mut self, eye: &Eye, target: &Target, lens: Lens, now: Instant) -> Option<Reason> {
        if target.own {
            return Some(Reason::Own);
        }
        let reason = match lens.marks.of(lens.viewer, target.subject) {
            Mark::Never => return Some(Reason::Never),
            Mark::Shown => Reason::Marked,
            Mark::None if !lens.covers() => Reason::Open,
            Mark::None if distance(eye.at, target.body.at) <= lens.settings.near => Reason::Near,
            Mark::None if heard(eye, target) => Reason::Loud,
            Mark::None => return None,
        };
        // In sight now: the hold runs on after the test stops showing it, rays or not.
        let pair = self.pairs.entry(target.subject).or_insert(Pair {
            reason: Reason::Hidden,
            clear_at: None,
            due: now,
            eye_at: eye.at,
            target_at: target.body.at,
            epoch: UNJUDGED,
        });
        pair.clear_at = Some(now);
        Some(reason)
    }

    /// A pair's verdict when no ray is due: not due yet, or neither end moved in the same scene
    /// (then due again as if the rays had said the same). None when its rays are due.
    fn waiting(
        &mut self,
        eye: &Eye,
        target: &Target,
        epoch: u64,
        (settings, now): (&Settings, Instant),
    ) -> Option<Reason> {
        let pair = self.pairs.get_mut(&target.subject)?;
        if now < pair.due {
            return Some(current(pair, settings, now));
        }
        let still = pair.epoch == epoch
            && distance(pair.eye_at, eye.at) <= STILL
            && distance(pair.target_at, target.body.at) <= STILL;
        if !still {
            return None;
        }
        settle(pair, pair.reason, settings, now);
        Some(current(pair, settings, now))
    }

    /// The rays of the due pairs, most overdue and nearest first, within the budget.
    fn run_due(
        &mut self,
        eye: &Eye,
        (targets, mut due): (&[Target], Vec<usize>),
        lens: Lens,
        now: Instant,
        reasons: &mut BTreeMap<Subject, Reason>,
    ) -> Spent {
        let settings = lens.settings;
        let overdue = |pairs: &BTreeMap<Subject, Pair>, target: &Target| {
            pairs.get(&target.subject).map_or(Duration::MAX, |pair| {
                now.saturating_duration_since(pair.due)
            })
        };
        due.sort_by(|a, b| {
            let (a, b) = (&targets[*a], &targets[*b]);
            overdue(&self.pairs, b)
                .cmp(&overdue(&self.pairs, a))
                .then(distance(eye.at, a.body.at).total_cmp(&distance(eye.at, b.body.at)))
        });
        let mut rays = Rays::new(lens.scene, eye.bucket, Some(settings.rays));
        let mut capped = false;
        let lookahead = settings.lookahead.as_secs_f32();
        for index in due {
            let target = &targets[index];
            let judged = by_rays(eye, &target.body, (settings.margin, lookahead), &mut rays);
            let reason = match judged {
                Some(reason) => {
                    let pair = self.pairs.entry(target.subject).or_insert(Pair {
                        reason,
                        clear_at: None,
                        due: now,
                        eye_at: eye.at,
                        target_at: target.body.at,
                        epoch: lens.scene.epoch(),
                    });
                    (pair.eye_at, pair.target_at, pair.epoch) =
                        (eye.at, target.body.at, lens.scene.epoch());
                    settle(pair, reason, settings, now);
                    current(pair, settings, now)
                }
                None => {
                    capped = true;
                    self.unreached(target.subject, settings, now)
                }
            };
            reasons.insert(target.subject, reason);
        }
        Spent {
            rays: rays.spent,
            capped,
            ..Spent::default()
        }
    }

    /// A due pair the budget did not reach: its verdict stays, but one overdue by more than the
    /// look-ahead (or never judged) is shown.
    fn unreached(&self, subject: Subject, settings: &Settings, now: Instant) -> Reason {
        match self.pairs.get(&subject) {
            Some(pair)
                if pair.epoch != UNJUDGED
                    && now.saturating_duration_since(pair.due) <= settings.lookahead =>
            {
                current(pair, settings, now)
            }
            _ => Reason::Overdue,
        }
    }

    /// The last verdict of `subject`, if it was judged.
    pub(crate) fn reason(&self, subject: Subject) -> Option<Reason> {
        self.last.get(&subject).copied()
    }

    /// What the last view cost and found.
    pub(crate) fn spent(&self) -> Spent {
        self.spent
    }

    /// Forget every pair: nothing hides now.
    pub(crate) fn clear(&mut self) {
        self.pairs.clear();
        self.last.clear();
        self.spent = Spent::default();
    }
}

/// Whether the viewer hears `target`: it is loud and within its range.
fn heard(eye: &Eye, target: &Target) -> bool {
    target
        .loud
        .is_some_and(|range| distance(eye.at, target.body.at) <= range)
}

/// A pair's verdict now: what its rays said, held while it was in sight within the hold.
fn current(pair: &Pair, settings: &Settings, now: Instant) -> Reason {
    if pair.reason.shown() {
        return pair.reason;
    }
    let held = pair
        .clear_at
        .is_some_and(|at| now.saturating_duration_since(at) < settings.hold);
    if held { Reason::Held } else { pair.reason }
}

/// Keep what the rays said of a pair at `now` and when it is due again.
fn settle(pair: &mut Pair, reason: Reason, settings: &Settings, now: Instant) {
    pair.reason = reason;
    if reason.shown() {
        pair.clear_at = Some(now);
        pair.due = now + settings.hold * SHOWN_AGAIN.0 / SHOWN_AGAIN.1;
    } else {
        pair.due = now + settings.lookahead / HIDDEN_AGAIN;
    }
}

/// Each (player, vehicle) couple: a vehicle is shown when someone in it is, and then everyone in
/// it; never shown stays hidden.
fn couple(reasons: &mut BTreeMap<Subject, Reason>, couples: &[(Subject, Subject)]) {
    let shown = |reasons: &BTreeMap<Subject, Reason>, subject| {
        reasons.get(&subject).is_some_and(|reason| reason.shown())
    };
    let lift = |reasons: &mut BTreeMap<Subject, Reason>, subject| {
        if let Some(reason) = reasons.get_mut(&subject)
            && *reason == Reason::Hidden
        {
            *reason = Reason::Coupled;
        }
    };
    for (rider, vehicle) in couples {
        if shown(reasons, *rider) {
            lift(reasons, *vehicle);
        }
    }
    for (rider, vehicle) in couples {
        if shown(reasons, *vehicle) {
            lift(reasons, *rider);
        }
    }
}

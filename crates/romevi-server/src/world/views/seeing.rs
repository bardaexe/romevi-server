// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A view's players and entities judged by sight before the view is made
//! (`crate::world::sight`): what is hidden is left out of what the view may carry, exactly as
//! what is out of range, so the view, its deltas and its encoder stay as they are. And what left
//! the view lately, which a hit is judged against.
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;
use romevi_session::{PlayerId, Transform};

use super::{Candidate, LEAVE_RADIUS, Viewer};
use crate::world::sight::loud::louder;
use crate::world::sight::pairs::{Lens, Target};
use crate::world::sight::points::{Body, Eye, PERSON, size};
use crate::world::sight::{DROPPED_KEEP, Reason, Subject};

/// What a view's targets are, as sight takes them: the other players (each with the pose the
/// viewer is shown) and the entity candidates, and who sits in which entity.
pub(crate) struct Seen<'a> {
    pub(crate) others: &'a mut Vec<(PlayerId, Option<Transform>)>,
    pub(crate) candidates: &'a mut Vec<Candidate>,
    pub(crate) rides: &'a [(PlayerId, EntityId)],
    /// Each fastened entity and what it hangs from.
    pub(crate) hung: &'a [(EntityId, Subject)],
    /// What a spectator follows: always shown to them.
    pub(crate) followed: Option<Subject>,
    /// Who fired lately, heard how far (metres).
    pub(crate) shots: &'a BTreeMap<Subject, f32>,
}

/// A player's pose as sight takes it: their place, and the velocity of what carries them.
pub(crate) fn body(pose: Transform) -> Body {
    Body {
        at: pose.position(),
        velocity: pose
            .ride()
            .map_or(pose.action().velocity, |ride| ride.velocity),
        size: PERSON,
    }
}

/// A fastened entity is listed exactly when what it hangs from is (`viewer`'s own body always is):
/// a prop in the hand of a player behind a wall would tell where they are. One a resource hid
/// stays out, and one the viewer sits in stays in.
fn with_what_carries(seen: &mut Seen, viewer: PlayerId) {
    if seen.hung.is_empty() {
        return;
    }
    let hung: BTreeMap<EntityId, Subject> = seen.hung.iter().copied().collect();
    let listed: BTreeSet<EntityId> = seen.candidates.iter().map(|listed| listed.id).collect();
    let others = &seen.others;
    seen.candidates.retain(|candidate| {
        candidate.mine
            || hung.get(&candidate.id).is_none_or(|root| match root {
                Subject::Player(id) => *id == viewer || others.iter().any(|(other, _)| other == id),
                Subject::Entity(id) => listed.contains(id),
            })
    });
}

impl Viewer {
    /// Leave out of `seen` what `eye` cannot see at `now`, judged with `lens`. With nothing to
    /// hide (no eye, `visibility off` or an empty scene, and no never-shown mark) it is left as
    /// it is and the pairs are forgotten.
    pub(crate) fn see(&mut self, eye: Option<Eye>, mut seen: Seen, (lens, now): (Lens, Instant)) {
        self.judge(eye, &mut seen, (lens, now));
        with_what_carries(&mut seen, lens.viewer);
    }

    /// [`Viewer::see`] by sight alone.
    fn judge(&mut self, eye: Option<Eye>, seen: &mut Seen, (lens, now): (Lens, Instant)) {
        let Some(eye) = eye.filter(|_| !lens.hides_nothing()) else {
            self.pairs.clear();
            return;
        };
        let mut targets: Vec<Target> = seen
            .others
            .iter()
            .filter_map(|(id, pose)| {
                let body = body((*pose)?);
                let near = crate::world::sight::points::distance(eye.at, body.at);
                let subject = Subject::Player(*id);
                (near <= LEAVE_RADIUS).then_some(Target {
                    subject,
                    body,
                    own: seen.followed == Some(subject),
                    loud: seen.shots.get(&subject).copied(),
                })
            })
            .collect();
        targets.extend(seen.candidates.iter().map(|candidate| Target {
            subject: Subject::Entity(candidate.id),
            body: Body {
                at: candidate.at,
                velocity: candidate.velocity,
                size: size(candidate.kind),
            },
            own: candidate.mine || seen.followed == Some(Subject::Entity(candidate.id)),
            loud: louder(
                candidate.loud,
                seen.shots.get(&Subject::Entity(candidate.id)).copied(),
            ),
        }));
        let couples: Vec<(Subject, Subject)> = seen
            .rides
            .iter()
            .map(|(player, entity)| (Subject::Player(*player), Subject::Entity(*entity)))
            .collect();
        let reasons = self.pairs.judge(&eye, &targets, &couples, (lens, now));
        let shown = |subject| reasons.get(&subject).is_none_or(|reason| reason.shown());
        seen.others.retain(|(id, _)| shown(Subject::Player(*id)));
        seen.candidates
            .retain(|candidate| shown(Subject::Entity(candidate.id)));
    }

    /// What the view listed before it was made (`listed`) and after: what it dropped is kept
    /// for [`DROPPED_KEEP`] from `now`.
    pub(crate) fn note_dropped(
        &mut self,
        (players, entities): (BTreeSet<PlayerId>, BTreeSet<EntityId>),
        now: Instant,
    ) {
        let dropped = players
            .difference(&self.shown)
            .map(|id| Subject::Player(*id))
            .chain(
                entities
                    .difference(&self.entities)
                    .map(|id| Subject::Entity(*id)),
            );
        for subject in dropped.collect::<Vec<_>>() {
            self.dropped.insert(subject, now);
        }
        self.dropped
            .retain(|_, at| now.saturating_duration_since(*at) <= DROPPED_KEEP);
    }

    /// What the view lists now: its players and its entities in range.
    pub(crate) fn listed(&self) -> (BTreeSet<PlayerId>, BTreeSet<EntityId>) {
        (self.shown.clone(), self.entities.clone())
    }

    /// Whether the game had `subject` at `now` or within `within` before it: in view, or
    /// dropped from it that lately.
    pub(crate) fn saw(&self, subject: Subject, now: Instant, within: Duration) -> bool {
        let now_in = match subject {
            Subject::Player(id) => self.shown.contains(&id),
            Subject::Entity(id) => self.entities.contains(&id),
        };
        now_in
            || self
                .dropped
                .get(&subject)
                .is_some_and(|at| now.saturating_duration_since(*at) <= within)
    }

    /// Sight's last verdict of `subject` for this viewer, if it was judged.
    pub(crate) fn reason(&self, subject: Subject) -> Option<Reason> {
        self.pairs.reason(subject)
    }

    /// What sight cost and found in the last view.
    pub(crate) fn sight_spent(&self) -> crate::world::sight::pairs::Spent {
        self.pairs.spent()
    }
}

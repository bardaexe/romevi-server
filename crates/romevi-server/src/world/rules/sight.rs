// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sight's rules (`crate::world::sight`): the occluder boxes of server.cfg, the console and the
//! resources, the resources' marks, what a player is shown and why, and the cover checks of a
//! hit and of an explosion.
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use crate::world::fights::{self, Fighter, Refusal, Shot, weapons};
use crate::world::roster::Sight;
use crate::world::sight::boxes::Refused;
use crate::world::sight::points::{Body, Eye, PERSON};
use crate::world::sight::verdict::exposed;
use crate::world::sight::{
    EYE_HEIGHT, HitCover, Occluder, Reason, Settings, Subject, UNSEEN_GRACE,
};
use crate::world::{Moment, World};

/// What a player or a shared entity's id names, for sight.
pub(crate) fn subject_of(id: u64) -> Subject {
    match EntityId::new(id) {
        Some(entity) => Subject::Entity(entity),
        None => Subject::Player(PlayerId::new(id)),
    }
}

/// Why something was not hidden, or let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotHidden {
    /// The player left, or the entity is gone.
    Gone,
    /// The server holds as many marks as it can.
    Limit,
}

/// An eye at a point (a shot's origin, a blast's centre): its own place is that far below.
fn eye_at(point: [f32; 3], bucket: u32) -> Eye {
    Eye {
        at: [point[0], point[1], point[2] - EYE_HEIGHT],
        velocity: [0.0; 3],
        in_vehicle: false,
        bucket,
    }
}

impl<L> World<L> {
    /// Box `name` of server.cfg or the console, in every bucket: made, or replaced.
    pub(crate) fn name_occluder(&mut self, name: &str, occluder: Occluder) -> Result<(), Refused> {
        self.sight.occluders.name(name, occluder)?;
        self.sight.rebuild();
        Ok(())
    }

    /// Box `name` removed: whether there was one.
    pub(crate) fn unname_occluder(&mut self, name: &str) -> bool {
        let gone = self.sight.occluders.unname(name);
        if gone {
            self.sight.rebuild();
        }
        gone
    }

    /// A box of `resource`'s: its id.
    pub(crate) fn make_occluder(
        &mut self,
        resource: &str,
        occluder: Occluder,
    ) -> Result<u32, Refused> {
        let id = self.sight.occluders.make(resource, occluder)?;
        self.sight.rebuild();
        Ok(id)
    }

    /// `resource`'s box `id` removed: whether it was there.
    pub(crate) fn remove_occluder(&mut self, resource: &str, id: u32) -> bool {
        let gone = self.sight.occluders.remove(resource, id);
        if gone {
            self.sight.rebuild();
        }
        gone
    }

    /// `resource` stopped: its boxes and marks go.
    pub(crate) fn sight_stopped(&mut self, resource: &str) {
        if self.sight.occluders.stopped(resource) {
            self.sight.rebuild();
        }
        self.sight.marks_mut().stopped(resource);
    }

    /// `resource` makes `subject` shown to everyone in range whatever stands between, or lets
    /// go. False at the limit.
    pub(crate) fn set_always_shown(
        &mut self,
        subject: Subject,
        resource: &str,
        shown: bool,
    ) -> bool {
        self.forget_gone_marks();
        self.sight.marks_mut().set_always(subject, resource, shown)
    }

    /// Whether `subject` is on the server.
    fn present(&self, subject: Subject) -> bool {
        match subject {
            Subject::Player(id) => self.players.contains_key(&id),
            Subject::Entity(id) => self.entities.get(id).is_some(),
        }
    }

    /// `resource` hides `subject` from everyone (but whom it is shown to by name, and those who
    /// see all), or lets go.
    pub(crate) fn set_hidden(
        &mut self,
        subject: Subject,
        resource: &str,
        hidden: bool,
    ) -> Result<(), NotHidden> {
        self.forget_gone_marks();
        if !self.present(subject) {
            return Err(NotHidden::Gone);
        }
        let held = self.sight.marks_mut().set_hidden(subject, resource, hidden);
        if held { Ok(()) } else { Err(NotHidden::Limit) }
    }

    /// Whether some resource hides `subject`; false when it is gone.
    pub(crate) fn is_hidden(&self, subject: Subject) -> bool {
        self.sight.marks().hidden(subject) && self.present(subject)
    }

    /// `resource` makes `subject` always (`Some(true)`) or never (`Some(false)`) shown to
    /// `viewer`, or leaves it to sight. False at the limit.
    pub(crate) fn set_shown_to(
        &mut self,
        (viewer, subject): (PlayerId, Subject),
        resource: &str,
        shown: Option<bool>,
    ) -> bool {
        self.forget_gone_marks();
        self.sight
            .marks_mut()
            .set_shown_to((viewer, subject), resource, shown)
    }

    /// `resource` makes `viewer` see everything in range, or lets go. False at the limit.
    pub(crate) fn set_sees_all(&mut self, viewer: PlayerId, resource: &str, all: bool) -> bool {
        self.sight.marks_mut().set_sees_all(viewer, resource, all)
    }

    /// Marks of entities that are gone go: an entity's id is never used again.
    fn forget_gone_marks(&mut self) {
        let gone: Vec<Subject> = self
            .sight
            .marks()
            .entities()
            .filter(|id| self.entities.get(*id).is_none())
            .map(Subject::Entity)
            .collect();
        for subject in gone {
            self.sight.marks_mut().forget(subject);
        }
    }
}

impl<L: Sight> World<L> {
    /// Whether `viewer`'s game is shown `subject` now: in its view.
    pub(crate) fn can_see(&self, viewer: PlayerId, subject: Subject) -> bool {
        let Some(seat) = self.seats.get(&viewer) else {
            return false;
        };
        match subject {
            Subject::Player(id) => seat.link.shows(id),
            Subject::Entity(id) => seat.link.in_range(id),
        }
    }

    /// Who each seated player's game is shown now, by player: what
    /// `Player.OnSightGained` and `Player.OnSightLost` are told from
    /// (`crate::world::sight::watch`). Each seat's viewer lock is taken under the world's.
    pub(crate) fn sights(&self) -> BTreeMap<PlayerId, BTreeSet<PlayerId>> {
        self.seats
            .iter()
            .map(|(id, seat)| (*id, seat.link.shown()))
            .collect()
    }

    /// Why `viewer`'s game is shown `subject` or not: sight's last verdict, or none when it
    /// was not judged (out of range, another bucket, or nothing hides anything).
    pub(crate) fn why(&self, viewer: PlayerId, subject: Subject) -> Option<Reason> {
        self.seats.get(&viewer)?.link.reason(subject)
    }

    /// The cover checks of a hit the referee would take from `claimant`'s game: refused (or,
    /// with `hit_cover log`, counted and logged) when the target was not in that game's view
    /// lately, or when no ray reaches it from round the shot's origin. Nothing is checked with
    /// `hit_cover off` or an empty scene.
    pub(crate) fn cover(
        &mut self,
        claimant: PlayerId,
        shot: &Shot,
        target: Option<[f32; 3]>,
        (moment, window, settings): (Moment, u32, &Settings),
    ) -> Result<(), Refusal> {
        if settings.hit_cover == HitCover::Off || self.sight.scene().is_empty() {
            return Ok(());
        }
        let Some(refusal) = self.uncovered(claimant, shot, target, (moment, window, settings))
        else {
            return Ok(());
        };
        if settings.hit_cover == HitCover::Refuse {
            self.sight.counts.refused += 1;
            return Err(refusal);
        }
        self.sight.counts.would_refuse += 1;
        info!(
            "player",
            "a hit by player {} on {} was taken that hit_cover refuse would refuse ({refusal:?})",
            claimant.get(),
            shot.hit.target
        );
        Ok(())
    }

    /// Why a hit fails the cover checks, if it does. `target`: where the target was when the
    /// shooter saw it.
    fn uncovered(
        &self,
        claimant: PlayerId,
        shot: &Shot,
        target: Option<[f32; 3]>,
        (moment, window, settings): (Moment, u32, &Settings),
    ) -> Option<Refusal> {
        let subject = subject_of(shot.hit.target);
        let within = Duration::from_millis(u64::from(window)) + UNSEEN_GRACE;
        let seen = self
            .seats
            .get(&claimant)
            .is_some_and(|seat| seat.link.saw(subject, moment.now, within));
        if !seen {
            return Some(Refusal::Unseen);
        }
        if weapons::class(shot.weapon).close() {
            return None;
        }
        let bucket = self.entities.routing.bucket_of(claimant);
        let body = Body {
            at: target?,
            velocity: [0.0; 3],
            size: PERSON,
        };
        let scene = self.sight.scene();
        let from = eye_at(shot.origin, bucket);
        let open = exposed(
            (&scene, bucket),
            &from,
            &body,
            Some(shot.hit.point),
            settings.margin,
        );
        (!open).then_some(Refusal::Cover)
    }

    /// Whether an explosion at `at` in `bucket` reaches a player who was at `victim`: on doubt
    /// it does. With `hit_cover off` or an empty scene, always.
    pub(crate) fn blast_reaches(
        &self,
        (at, bucket): ([f32; 3], u32),
        victim: [f32; 3],
        settings: &Settings,
    ) -> bool {
        let scene = self.sight.scene();
        if settings.hit_cover == HitCover::Off || scene.is_empty() {
            return true;
        }
        let body = Body {
            at: victim,
            velocity: [0.0; 3],
            size: PERSON,
        };
        exposed(
            (&scene, bucket),
            &eye_at(at, bucket),
            &body,
            None,
            settings.margin,
        )
    }
}

/// Where `fighter` was at server time `when` (its place now when its history has none).
pub(crate) fn place_then(fighter: &Fighter, when: u32) -> Option<[f32; 3]> {
    let now = fighter.position?;
    Some(fighter.history.at(when).unwrap_or(now))
}

/// The time a hit is judged at, as [`fights::judge`] takes it.
pub(crate) fn judged_at(shot: &Shot, moment: Moment, window: u32) -> u32 {
    fights::rewound(shot.seen, moment.clock, window)
}

#[cfg(test)]
mod tests;

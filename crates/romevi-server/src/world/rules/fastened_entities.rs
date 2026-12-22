// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Objects and vehicles fastened to a player or a shared entity (`object:AttachTo`,
//! `vehicle:AttachTo`): the checks before, the endings after (`Entity.OnDetached`), and where the
//! server has them meanwhile.
//!
//! Nobody simulates a fastened entity: every game attaches its own copy to its own copy of the
//! target, so no motion of it goes over the network. The server keeps it where its target is
//! ([`World::settle_fastened_entities`]), near enough for the views' range, and a view shows it
//! exactly when it shows the target. Let go, it stands where the target had it and the nearest
//! game takes it over.

use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{Body, EntityId, Role, Take};
use romevi_session::resource::Event;
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::distance;
use crate::world::fastenings::{ENTITY_DETACHED, Ended, How};
use crate::world::rules::told;

/// `offset` in the space of something that faces `heading` (degrees), along the world's axes.
fn turned([x, y, z]: [f32; 3], heading: f32) -> [f32; 3] {
    let (sin, cos) = heading.to_radians().sin_cos();
    [x * cos - y * sin, x * sin + y * cos, z]
}

/// How far a target moves before the server moves what is fastened to it, in metres: the views'
/// ranges are far wider, and each move is sent to the games that show it.
const FOLLOW_STEP: f32 = 5.0;

impl<L> World<L> {
    /// Fasten entity `subject` (a prop or a vehicle) to `target` (a player's id or a shared
    /// entity's) as `how` says, replacing what it had: every game that shows both is told, and no
    /// game simulates it any more. Refused as a player is ([`World::attach_player`]), and as
    /// `invalid` for a ped, a pickup and a door.
    pub(crate) fn attach_entity(
        &mut self,
        subject: EntityId,
        target: u64,
        how: How,
        requires_spawn: bool,
    ) -> Result<Decisions, &'static str> {
        let entity = self.entities.get(subject).ok_or("gone")?;
        let fits = match entity.object() {
            Some(object) => object.role == Role::Prop,
            None => entity.ped().is_none(),
        };
        if !fits {
            return Err("invalid");
        }
        let (bucket, here) = (entity.bucket, entity.position());
        self.may_fasten(
            (u64::from(subject.get()), bucket, Some(here)),
            target,
            requires_spawn,
        )?;
        let mut decisions = Decisions::default();
        told(self.entities.set_fastened(subject, true), &mut decisions);
        let order = self
            .fastenings
            .fasten(u64::from(subject.get()), target, how);
        decisions.everyone.push(order);
        self.follow_target(subject, target);
        Ok(decisions)
    }

    /// Let entity `subject` go at `now` for `ended`: it stands where its target had it, every
    /// game is told and `Entity.OnDetached` hears it. None when it was fastened to nothing.
    pub(crate) fn detach_entity(
        &mut self,
        subject: EntityId,
        ended: Ended,
        now: Instant,
    ) -> Option<Decisions> {
        let (_, how) = self.fastenings.of(u64::from(subject.get()))?;
        let (target, order) = self.fastenings.unfasten(u64::from(subject.get()), now)?;
        let mut decisions = Decisions::default();
        told(self.entities.set_fastened(subject, false), &mut decisions);
        let place = self.stands_at(target).map(|(at, heading)| {
            let offset = turned(how.offset, heading);
            let position = std::array::from_fn(|axis| at[axis] + offset[axis]);
            (position, heading + how.rotation[2])
        });
        // A new generation in any case: every game puts its copy, and its next simulator takes
        // it from there. A place off the map leaves it where it was.
        let _ = self.entities.change(subject, Take::ALL, |body: &mut Body| {
            body.velocity = [0.0; 3];
            if let Some((position, heading)) = place {
                body.position = position;
                body.rotation = [0.0, 0.0, heading];
            }
        });
        decisions.everyone.push(order);
        let gone = ended == Ended::TargetGone;
        let target = if gone { json!(null) } else { json!(target) };
        let body =
            json!({"entity": u64::from(subject.get()), "target": target, "reason": ended.word()});
        if let Ok(event) = Event::new(ENTITY_DETACHED, vec![body]) {
            decisions.resources.push((0, event));
        }
        Some(decisions)
    }

    /// Every [`crate::world::entities::MAINTAIN_EVERY`]: the fastened entities whose target is
    /// gone, died or is in another routing bucket are let go, those deleted are forgotten, and
    /// the rest is kept where its target is.
    pub(crate) fn settle_fastened_entities(&mut self, now: Instant) -> Decisions {
        let mut decisions = Decisions::default();
        for (subject, target) in self.fastenings.entities_due(now) {
            let Some(bucket) = self.entities.get(subject).map(|entity| entity.bucket) else {
                self.fastenings.left(u64::from(subject.get()));
                continue;
            };
            match self.ending(target, bucket) {
                Some(ended) => {
                    decisions.extend(self.detach_entity(subject, ended, now).unwrap_or_default());
                }
                None => self.follow_target(subject, target),
            }
        }
        decisions
    }

    /// The server has `subject` where `target` is, once that moved [`FOLLOW_STEP`] from it.
    fn follow_target(&mut self, subject: EntityId, target: u64) {
        let Some((at, _)) = self.stands_at(target) else {
            return;
        };
        let far = self
            .entities
            .get(subject)
            .is_some_and(|entity| distance(entity.position(), at) > FOLLOW_STEP);
        if far {
            self.entities.carry_to(subject, at);
        }
    }

    /// Where a target is and its heading in degrees.
    fn stands_at(&self, target: u64) -> Option<([f32; 3], f32)> {
        if let Some(entity) = EntityId::new(target) {
            let body = self.entities.get(entity)?.body.unpack().ok()?;
            return Some((body.position, body.heading()));
        }
        let pose = self.pose(PlayerId::new(target))?;
        Some((pose.position(), pose.heading().to_degrees()))
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players fastened to a player or a shared entity (`player:AttachTo`): the checks before, the
//! endings after (`Player.OnDetached`), and what every game is told (`Order::Fastened`).

use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use serde_json::json;

use crate::world::World;
use crate::world::carries::Ended as CarryEnded;
use crate::world::decisions::Decisions;
use crate::world::fastenings::{Ended, How, MAX_REACH, PLAYER_DETACHED};

/// Where a target is, and what of it counts: its place, its routing bucket, whether it died and,
/// for a player, whether they are in the world.
struct Target {
    at: Option<[f32; 3]>,
    bucket: u32,
    dead: bool,
    present: bool,
}

impl<L> World<L> {
    /// Fasten player `subject` to `target` (a player's id or a shared entity's) as `how` says,
    /// replacing what they had: every game that shows both is told. Refused as `gone` (either is not here),
    /// `not-spawned` (either player is not in the world), `dead` (the target is a dead player or
    /// ped), `bucket`, `too-far` (more than [`MAX_REACH`] apart) or `invalid` (themselves, or a
    /// cycle or a chain too long).
    pub(crate) fn attach_player(
        &mut self,
        subject: PlayerId,
        target: u64,
        how: How,
        requires_spawn: bool,
    ) -> Result<Decisions, &'static str> {
        if !self.seats.contains_key(&subject) {
            return Err("gone");
        }
        if !self.in_world(subject, requires_spawn) {
            return Err("not-spawned");
        }
        let bucket = self.entities.routing.bucket_of(subject);
        let here = self.pose(subject).map(|pose| pose.position());
        self.may_fasten((subject.get(), bucket, here), target, requires_spawn)?;
        let mut decisions = Decisions::default();
        // One thing moves a body: a carry that holds the subject, or the target on them, ends.
        if let Some((_, carried)) = self.carry_of(subject)
            && (carried == subject.get() || carried == target)
        {
            self.end_carry(subject, CarryEnded::Dropped, &mut decisions);
        }
        // Their game takes them wherever the target is: the next pose is not judged for speed.
        if let Some(seat) = self.seats.get_mut(&subject) {
            seat.motion.restart();
        }
        let order = self.fastenings.fasten(subject.get(), target, how);
        decisions.everyone.push(order);
        Ok(decisions)
    }

    /// Whether `subject` (a player's id or an entity's, in `bucket`, at `here`) may be fastened to
    /// `target`, or why not.
    pub(super) fn may_fasten(
        &self,
        (subject, bucket, here): (u64, u32, Option<[f32; 3]>),
        target: u64,
        requires_spawn: bool,
    ) -> Result<(), &'static str> {
        if self.fastenings.invalid(subject, target) {
            return Err("invalid");
        }
        let found = self.target(target, requires_spawn).ok_or("gone")?;
        if !found.present {
            return Err("not-spawned");
        }
        if found.dead {
            return Err("dead");
        }
        if found.bucket != bucket {
            return Err("bucket");
        }
        if let (Some(here), Some(there)) = (here, found.at)
            && crate::world::entities::distance(here, there) > MAX_REACH
        {
            return Err("too-far");
        }
        Ok(())
    }

    /// Why what is in `bucket` can no longer be fastened to `target`, if it cannot: the target
    /// is gone, died or is in another routing bucket.
    pub(super) fn ending(&self, target: u64, bucket: u32) -> Option<Ended> {
        match self.target(target, false) {
            None => Some(Ended::TargetGone),
            Some(found) if found.dead => Some(Ended::TargetDied),
            Some(found) if found.bucket != bucket => Some(Ended::Bucket),
            Some(_) => None,
        }
    }

    /// Let player `subject` go at `now` for `ended`: every game is told and `Player.OnDetached`
    /// hears it. None when they were fastened to nothing.
    pub(crate) fn detach_player(
        &mut self,
        subject: PlayerId,
        ended: Ended,
        now: Instant,
    ) -> Option<Decisions> {
        let (target, order) = self.fastenings.unfasten(subject.get(), now)?;
        let mut decisions = Decisions::default();
        decisions.everyone.push(order);
        let gone = ended == Ended::TargetGone;
        let target = if gone { json!(null) } else { json!(target) };
        if let Ok(event) = Event::new(
            PLAYER_DETACHED,
            vec![json!(subject.get()), target, json!(ended.word())],
        ) {
            decisions.resources.push((subject.get(), event));
        }
        Some(decisions)
    }

    /// A resource had `carrier` pick `carried` up at `now`: the carry moves that body now, so
    /// what `carried` was fastened to lets them go, and so does `carried` its carrier.
    pub(crate) fn unfasten_for_carry(
        &mut self,
        carrier: PlayerId,
        carried: PlayerId,
        now: Instant,
    ) -> Decisions {
        let mut decisions = self
            .detach_player(carried, Ended::Detached, now)
            .unwrap_or_default();
        let on_carried = self.fastenings.of(carrier.get());
        if on_carried.is_some_and(|(target, _)| target == carried.get())
            && let Some(ending) = self.detach_player(carrier, Ended::Detached, now)
        {
            decisions.extend(ending);
        }
        decisions
    }

    /// End player `subject`'s fastening at `now` when it no longer holds: its target is gone,
    /// died or is in another routing bucket. Also what games are still to be told of players
    /// who left while fastened.
    pub(crate) fn settle_fastening(&mut self, subject: PlayerId, now: Instant) -> Decisions {
        let mut decisions = Decisions::default();
        if self.fastenings.is_empty() {
            return decisions;
        }
        if let Some(order) = self.fastenings.take_unsaid() {
            decisions.everyone.push(order);
        }
        self.fastenings.forget_released(now);
        let Some((target, _)) = self.fastenings.of(subject.get()) else {
            return decisions;
        };
        let bucket = self.entities.routing.bucket_of(subject);
        if let Some(ended) = self.ending(target, bucket)
            && let Some(ending) = self.detach_player(subject, ended, now)
        {
            decisions.extend(ending);
        }
        decisions
    }

    /// What player `subject` is fastened to, and how.
    pub(crate) fn fastened_to(&self, subject: PlayerId) -> Option<(u64, How)> {
        self.fastenings.of(subject.get())
    }

    /// What an entity is fastened to, and how.
    pub(crate) fn entity_fastened_to(&self, subject: EntityId) -> Option<(u64, How)> {
        self.fastenings.of(subject.get().into())
    }

    /// The players and entities fastened to `target` (a player's id or an entity's), by id.
    pub(crate) fn fastened_from(&self, target: u64) -> Vec<u64> {
        self.fastenings.attached_to(target)
    }

    /// Whether player `id`'s motion is carried at `now` (fastened, or let go just now): the motion
    /// check does not judge its speed.
    pub(crate) fn carried(&self, id: PlayerId, now: Instant) -> bool {
        self.fastenings.carried(id.get(), now)
    }

    /// A target by its id: a seated player (in the world, as `requires_spawn` counts it, or not)
    /// or a shared entity; none when there is neither.
    fn target(&self, id: u64, requires_spawn: bool) -> Option<Target> {
        if let Some(entity) = EntityId::new(id) {
            let entity = self.entities.get(entity)?;
            return Some(Target {
                at: Some(entity.body.position()),
                bucket: entity.bucket,
                dead: entity.ped().is_some() && entity.dead(),
                present: true,
            });
        }
        let player = PlayerId::new(id);
        let seat = self.seats.get(&player)?;
        Some(Target {
            at: self.pose(player).map(|pose| pose.position()),
            bucket: self.entities.routing.bucket_of(player),
            dead: seat.standing.dead(),
            present: self.in_world(player, requires_spawn),
        })
    }
}

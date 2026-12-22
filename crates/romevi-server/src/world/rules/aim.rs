// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player aims at (`fight.aim`, `player:GetAimTarget`, `Player.OnAimingAt`): their game's
//! word taken when the target is near and in their bucket (`crate::world::fights::aim`), and let
//! go when they stop aiming, die, despawn or the target goes.

use romevi_session::entity::EntityId;
use romevi_session::{Error, PlayerId, action};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::fights::aim::{self, Place};
use crate::world::roster::Requester;

impl<L> World<L> {
    /// `member`'s game says its player aims at `claim` (none: at nothing shared): taken as
    /// [`aim::taken`] allows, and a change heard by `Player.OnAimingAt`.
    pub(crate) fn aim_claim(
        &mut self,
        member: &Requester,
        claim: Option<u64>,
        requires_spawn: bool,
    ) -> Result<Decisions, Error> {
        let seat = self
            .seats
            .get(&member.id)
            .filter(|seat| seat.held_by(member))
            .ok_or(Error::Key)?;
        let alive = !seat.standing.dead() && self.aiming(member.id);
        let claim = claim.filter(|_| {
            alive && !self.spectating(member.id) && self.in_world(member.id, requires_spawn)
        });
        let taken = aim::taken(
            claim,
            self.place(member.id.get()),
            claim.and_then(|id| self.place(id)),
        );
        Ok(self.aim_now(member.id, taken))
    }

    /// At `id`'s sync: what they aim at let go when they no longer aim (their last pose says so,
    /// or they have none), died, or the target is gone, far or in another bucket.
    pub(crate) fn settle_aim(&mut self, id: PlayerId) -> Decisions {
        let Some(kept) = self.seats.get(&id).and_then(|seat| seat.aim) else {
            return Decisions::default();
        };
        let dead = self.seats.get(&id).is_some_and(|seat| seat.standing.dead());
        let still = !dead && self.aiming(id);
        let held = aim::taken(
            still.then_some(kept),
            self.place(id.get()),
            self.place(kept),
        );
        self.aim_now(id, held)
    }

    /// The shared thing player `id` aims at, as the server took it.
    pub(crate) fn aim_target(&self, id: PlayerId) -> Option<u64> {
        self.seats.get(&id)?.aim
    }

    /// Whether player `id`'s last accepted pose aims, and the point it aims at.
    pub(crate) fn aim_point(&self, id: PlayerId) -> (bool, Option<[f32; 3]>) {
        let Some(pose) = self.pose(id) else {
            return (false, None);
        };
        let aiming = pose.action().has(action::AIMING);
        (aiming, pose.combat().and_then(|combat| combat.aim))
    }

    fn aiming(&self, id: PlayerId) -> bool {
        self.aim_point(id).0
    }

    /// Player `id` aims at `now`: kept, and a change told to the resources.
    fn aim_now(&mut self, id: PlayerId, now: Option<u64>) -> Decisions {
        let mut decisions = Decisions::default();
        let Some(seat) = self.seats.get_mut(&id) else {
            return decisions;
        };
        let previous = std::mem::replace(&mut seat.aim, now);
        if previous != now
            && let Some(event) = aim::aiming_event(id.get(), now, previous)
        {
            decisions.resources.push((id.get(), event));
        }
        decisions
    }

    /// Where a player (by id) or a shared entity is, if it is here.
    fn place(&self, id: u64) -> Option<Place> {
        if let Some(entity) = EntityId::new(id) {
            let entity = self.entities.get(entity)?;
            return Some(Place {
                bucket: entity.bucket,
                at: entity.body.position(),
            });
        }
        let player = PlayerId::new(id);
        if self
            .seats
            .get(&player)
            .is_none_or(|seat| seat.left.is_some())
        {
            return None;
        }
        Some(Place {
            bucket: self.entities.routing.bucket_of(player),
            at: self.pose(player)?.position(),
        })
    }
}

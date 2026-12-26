// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared entity its simulating game lost (`entity.lost`): handed to another game that shows
//! it (`crate::world::entities`' `Registry::lost` holds the rule).

use std::time::Instant;

use romevi_session::Error;
use romevi_session::entity::EntityId;

use crate::world::World;
use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::entities::Removal;
use crate::world::entities::bounds::REPORT_CHECK;
use crate::world::entities::lost::MAX_LOST_PER_MINUTE;
use crate::world::roster::Requester;
use crate::world::rules::told;

impl<L> World<L> {
    /// `entity.lost` from `member`'s game: shared entity `entity`, which that game simulates, is
    /// gone from it. Nobody simulates it until the next hand-over round gives it to another
    /// game near it, never back to this one for `LOST_BLOCK` (30 s); one of the streets' own no
    /// other game can take leaves the world, and so does what a running street event's host lost.
    /// From a game that does not simulate it, nothing changes. Resources hear of the hand-over of an
    /// entity the game did not make itself. Past `MAX_LOST_PER_MINUTE` the owner's `check` says:
    /// refused, the entity stays with this game until it is handed over by distance.
    pub(crate) fn lost_entity(
        &mut self,
        member: &Requester,
        entity: u32,
        now: Instant,
        check: Check,
    ) -> Result<Decisions, Error> {
        let id = EntityId::new(u64::from(entity)).ok_or(Error::BadFrame)?;
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        if !held {
            return Err(Error::Key);
        }
        let mut decisions = Decisions::default();
        if !self.entities.may_lose(member.id, id, now) {
            let detail = || format!("more than {MAX_LOST_PER_MINUTE} entities lost in a minute");
            let rule = (REPORT_CHECK, check);
            if self.found(&mut decisions, member.id, rule, detail, now) {
                return Ok(decisions);
            }
        }
        let known = self.entities.get(id);
        let ambient = known.is_some_and(|e| e.of_the_game());
        // The script of an event removed what it made: it is gone for everyone.
        let removed = known.is_some_and(|e| e.event().is_some() && e.simulator == Some(member.id));
        let happenings = if removed {
            self.entities.take_out(id, Removal::Unseen)
        } else {
            self.entities.lost(member.id, id, now).unwrap_or_default()
        };
        if !ambient {
            told(happenings, &mut decisions);
        }
        Ok(decisions)
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped's fall on a resource's request, and what each game says it can do with shared peds
//! (`crate::world::peds` says why a fall is refused).
use std::time::{Duration, Instant};

use romevi_session::Error;
use romevi_session::entity::{
    Detail, EntityId, KNOCK_DOWN_MAX_MS, KNOCK_DOWN_MIN_MS, PedSupport, next_fall,
};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::holder;
use crate::world::peds::{GET_UP_ALLOWANCE, NoFall};
use crate::world::roster::Requester;

impl<L> World<L> {
    /// `ped:KnockDown`: ped `id` falls for `ms` milliseconds (kept within what a resource may
    /// ask for) and gets up by itself. Every game that shows it lets it fall once its view
    /// carries the new fall number; the task stays as it is.
    pub(crate) fn knock_down(&mut self, id: EntityId, ms: u16, now: Instant) -> Result<(), NoFall> {
        let entity = self.entities.get(id).ok_or(NoFall::Gone)?;
        if entity.ped().is_none() {
            return Err(NoFall::Gone);
        }
        if entity.dead() {
            return Err(NoFall::Dead);
        }
        if self.entities.seat_of(holder(id)).is_some() {
            return Err(NoFall::Seated);
        }
        if entity.life.down_until.is_some_and(|until| now < until) {
            return Err(NoFall::Down);
        }
        let able = entity
            .simulator
            .and_then(|player| self.seats.get(&player))
            .is_some_and(|seat| seat.ped_support.knock_down);
        if !able {
            return Err(NoFall::Unsupported);
        }
        let ms = ms.clamp(KNOCK_DOWN_MIN_MS, KNOCK_DOWN_MAX_MS);
        self.entities
            .set_detail(id, |detail| {
                if let Detail::Ped(ped) = detail {
                    ped.fall = next_fall(ped.fall);
                    ped.fall_ms = ms;
                }
            })
            .map_err(|_| NoFall::Gone)?;
        if let Some(entity) = self.entities.get_mut(id) {
            let lasts = Duration::from_millis(ms.into()) + GET_UP_ALLOWANCE;
            entity.life.down_until = Some(now + lasts);
        }
        Ok(())
    }

    /// `ped.support` from `member`'s game: what it can do with shared peds, kept for its seat
    /// until the session ends.
    pub(crate) fn ped_support(
        &mut self,
        member: &Requester,
        support: PedSupport,
    ) -> Result<Decisions, Error> {
        let seat = self
            .seats
            .get_mut(&member.id)
            .filter(|seat| seat.connection == member.connection)
            .ok_or(Error::Key)?;
        seat.ped_support = support;
        Ok(Decisions::default())
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped's fall on a resource's request, the way it fights hand to hand, and what each game says it
//! can do with shared peds (`crate::world::peds` says why a fall is refused).
use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, KNOCK_DOWN_MAX_MS, KNOCK_DOWN_MIN_MS, Kind, PedSupport};
use romevi_session::order::PedFights;
use romevi_session::{Error, Order, PlayerId};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{Refusal, holder};
use crate::world::peds::{GET_UP_ALLOWANCE, NoFall};
use crate::world::roster::Requester;

/// The most styles one order carries, so that it stays under a packet's limit.
const STYLES_PER_ORDER: usize = 1024;

impl<L> World<L> {
    /// `ped:KnockDown`: ped `id` falls for `ms` milliseconds (kept within what a resource may
    /// ask for) and gets up by itself, in the game that simulates it; its task stays as it is.
    pub(crate) fn knock_down(
        &mut self,
        id: EntityId,
        ms: u16,
        now: Instant,
    ) -> Result<Decisions, NoFall> {
        let entity = self.entities.get(id).ok_or(NoFall::Gone)?;
        if entity.kind != Kind::Ped {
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
        let simulator = entity
            .simulator
            .filter(|player| {
                self.seats
                    .get(player)
                    .and_then(|seat| seat.ped_support)
                    .is_some_and(|support| support.knock_down)
            })
            .ok_or(NoFall::Unsupported)?;
        let ms = ms.clamp(KNOCK_DOWN_MIN_MS, KNOCK_DOWN_MAX_MS);
        let entity = self.entities.get_mut(id).ok_or(NoFall::Gone)?;
        entity.life.down_until = Some(now + Duration::from_millis(ms.into()) + GET_UP_ALLOWANCE);
        let falls = PedFights {
            falls: vec![(id.get(), ms)],
            ..PedFights::default()
        };
        let mut decisions = Decisions::default();
        decisions.orders.push((simulator, Order::PedFights(falls)));
        Ok(decisions)
    }

    /// `ped:SetFightStyle`: ped `id` fights in `style` (its hash; 0 its own way); every game that
    /// said `ped.support` is told.
    pub(crate) fn set_fight_style(
        &mut self,
        id: EntityId,
        style: u32,
    ) -> Result<Decisions, Refusal> {
        let entity = self
            .entities
            .get_mut(id)
            .filter(|entity| entity.kind == Kind::Ped)
            .ok_or(Refusal::Unknown)?;
        let mut decisions = Decisions::default();
        if std::mem::replace(&mut entity.life.fight_style, style) == style {
            return Ok(decisions);
        }
        let told = Order::PedFights(PedFights {
            styles: vec![(id.get(), style)],
            ..PedFights::default()
        });
        let able: Vec<PlayerId> = self
            .seats
            .iter()
            .filter(|(_, seat)| seat.ped_support.is_some())
            .map(|(player, _)| *player)
            .collect();
        decisions.order(able, &told);
        Ok(decisions)
    }

    /// `ped.support` from `member`'s game: what it can do with shared peds, kept for its seat
    /// until the session ends. It is told every ped's fight style.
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
        seat.ped_support = Some(support);
        let styles: Vec<(u32, u32)> = self
            .entities
            .all()
            .filter(|entity| entity.life.fight_style != 0)
            .map(|entity| (entity.id.get(), entity.life.fight_style))
            .collect();
        let mut decisions = Decisions::default();
        for some in styles.chunks(STYLES_PER_ORDER) {
            let told = PedFights {
                styles: some.to_vec(),
                ..PedFights::default()
            };
            decisions.orders.push((member.id, Order::PedFights(told)));
        }
        Ok(decisions)
    }
}

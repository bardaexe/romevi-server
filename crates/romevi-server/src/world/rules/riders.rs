// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds that ride with a player (`Task::Ride`): the seat the ped's simulating game asks for in
//! the vehicle that player is in, given by the server; and the seat given up when the player is
//! no longer in that vehicle. A place a resource gives a ped ends a task that walks it about.
use std::time::Instant;

use romevi_session::entity::{Body, EntityId, Kind, Take, Task, take};
use romevi_session::{DRIVER, Error, PlayerId};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{Happening, Refusal, SEAT_REACH, distance, holder};
use crate::world::roster::{Requester, Sight};
use crate::world::rules::told;

impl<L: Sight> World<L> {
    /// `ped.ride` from `member`'s game: ped `entity`, which it simulates and which rides with a
    /// player, would take `seat` of `vehicle`. Given when the ped's task is to ride with a player
    /// who is in that vehicle, the seat is a passenger's and nobody has it.
    pub(crate) fn ride_seat(
        &mut self,
        member: &Requester,
        (entity, vehicle, seat): (u32, u32, i8),
        now: Instant,
    ) -> Result<Decisions, Error> {
        let id = EntityId::new(u64::from(entity)).ok_or(Error::BadFrame)?;
        let vehicle = EntityId::new(u64::from(vehicle)).ok_or(Error::BadFrame)?;
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        if !held {
            return Err(Error::Key);
        }
        let mut decisions = Decisions::default();
        if seat > DRIVER && self.rider_may_sit(member.id, id, vehicle) {
            let before = self.entities.seat_of(holder(id));
            if self.entities.sit_ped(id, vehicle, seat, now).is_ok()
                && let Some((from, from_seat)) = before.filter(|before| before.0 != vehicle)
            {
                let left = Happening::Left {
                    player: holder(id),
                    entity: from,
                    seat: from_seat,
                };
                told(vec![left], &mut decisions);
            }
        }
        Ok(decisions)
    }

    /// Whether `simulator`'s game may seat ped `id` in `vehicle`: it simulates the ped, whose
    /// task is to ride with a player sitting in that vehicle, and the ped is within
    /// [`SEAT_REACH`] of it, as a player must be (every game shows it seated at once).
    fn rider_may_sit(&self, simulator: PlayerId, id: EntityId, vehicle: EntityId) -> bool {
        let Some(ped) = self.entities.get(id) else {
            return false;
        };
        let Some(Task::Ride { player }) = ped.ped().map(|detail| &detail.task) else {
            return false;
        };
        let near = self
            .entities
            .get(vehicle)
            .is_some_and(|car| distance(ped.position(), car.position()) <= SEAT_REACH);
        near && ped.simulator == Some(simulator)
            && self
                .entities
                .seat_of(PlayerId::new(*player))
                .is_some_and(|(inside, _)| inside == vehicle)
    }

    /// A resource puts entity `id` at `position`: the server's word, which its simulating game
    /// takes up. A ped whose task walks it about stands there instead.
    pub(crate) fn place_entity(
        &mut self,
        id: EntityId,
        position: [f32; 3],
        now: Instant,
    ) -> Result<Decisions, Refusal> {
        let let_go = self
            .detach_entity(id, crate::world::fastenings::Ended::Moved, now)
            .unwrap_or_default();
        self.entities
            .change(id, Take::parts(take::POSITION), |body: &mut Body| {
                body.position = position;
            })?;
        let walking = self
            .entities
            .get(id)
            .and_then(|entity| entity.ped())
            .is_some_and(|ped| ped.task.moves());
        if walking {
            return self.give_task(id, Task::Stand, now);
        }
        Ok(let_go)
    }
}

impl<L> World<L> {
    /// Every ped riding with a player gives up its seat once that player is no longer in the
    /// vehicle: what that makes happen.
    pub(crate) fn keep_riders(&mut self) -> Vec<Happening> {
        let leaving: Vec<EntityId> = self
            .entities
            .all()
            .filter(|entity| entity.kind == Kind::Ped)
            .filter_map(|entity| match entity.ped().map(|detail| &detail.task) {
                Some(Task::Ride { player }) => Some((entity.id, PlayerId::new(*player))),
                _ => None,
            })
            .filter(|(ped, player)| {
                let ped_in = self
                    .entities
                    .seat_of(holder(*ped))
                    .map(|(inside, _)| inside);
                let player_in = self.entities.seat_of(*player).map(|(inside, _)| inside);
                ped_in.is_some() && ped_in != player_in
            })
            .map(|(ped, _)| ped)
            .collect();
        leaving
            .into_iter()
            .filter_map(|ped| {
                let (entity, seat) = self.entities.leave(holder(ped))?;
                Some(Happening::Left {
                    player: holder(ped),
                    entity,
                    seat,
                })
            })
            .collect()
    }
}

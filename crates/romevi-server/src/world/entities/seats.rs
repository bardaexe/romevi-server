// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who sits where: the seats the server gives and takes.

use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, Kind};
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};

use super::*;

/// A seat taken.
pub(crate) struct Sat {
    /// The seat the player had before, if any.
    pub from: Option<(EntityId, i8)>,
    pub happenings: Vec<Happening>,
}

pub(super) struct Occupant {
    pub(super) entity: EntityId,
    pub(super) seat: i8,
    pub(super) since: Instant,
    pub(super) away: Option<Instant>,
}

/// How long a ped keeps a seat whatever its game reports: a report made before the game had it
/// there must not take it out.
const SEAT_SETTLES: Duration = Duration::from_secs(1);

impl Registry {
    /// Ped `ped` is out of its vehicle in the game that simulates it (thrown off, or got out): its
    /// seat is free. What it left, when it was seated there for [`SEAT_SETTLES`].
    pub(crate) fn unseat_ped(&mut self, ped: EntityId, now: Instant) -> Option<(EntityId, i8)> {
        let since = self.occupants.get(&holder(ped))?.since;
        if now.saturating_duration_since(since) < SEAT_SETTLES {
            return None;
        }
        self.leave(holder(ped))
    }

    /// Seat ped `ped` in `seat` of vehicle `id` (a resource's order). The seat must be free or
    /// the ped's; a ped in another seat leaves it. A locked vehicle is no matter to a resource.
    /// `now` is when it sits.
    pub(crate) fn sit_ped(
        &mut self,
        ped: EntityId,
        id: EntityId,
        seat: i8,
        now: Instant,
    ) -> Result<(), Refusal> {
        if !(DRIVER..=MAX_SEAT).contains(&seat) {
            return Err(Refusal::Seat);
        }
        if self.entities.get(&ped).map(|e| e.kind) != Some(Kind::Ped) {
            return Err(Refusal::Unknown);
        }
        let vehicle = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        if vehicle.kind != Kind::Vehicle {
            return Err(Refusal::Unknown);
        }
        if self
            .entities
            .get(&ped)
            .is_some_and(|p| p.bucket != vehicle.bucket)
        {
            return Err(Refusal::Bucket);
        }
        let me = holder(ped);
        match vehicle.seats.get(&seat) {
            Some(other) if *other != me => return Err(Refusal::Taken),
            Some(_) => return Ok(()),
            None => {}
        }
        self.leave(me);
        if let Some(vehicle) = self.entities.get_mut(&id) {
            vehicle.seats.insert(seat, me);
            vehicle.idle_since = None;
        }
        self.occupants.insert(
            me,
            Occupant {
                entity: id,
                seat,
                since: now,
                away: None,
            },
        );
        Ok(())
    }

    /// The entity and seat `player` has, if any.
    pub(crate) fn seat_of(&self, player: PlayerId) -> Option<(EntityId, i8)> {
        self.occupants
            .get(&player)
            .map(|occupant| (occupant.entity, occupant.seat))
    }

    /// Seat `player` in `seat` of `id`. Unless `forced` (a resource's order), [`Registry::may_sit`]
    /// must allow it. A player in another seat leaves it; the driver's seat makes their
    /// game the simulator.
    pub(crate) fn sit(
        &mut self,
        player: PlayerId,
        id: EntityId,
        seat: i8,
        at: Option<[f32; 3]>,
        forced: bool,
        now: Instant,
    ) -> Result<Sat, Refusal> {
        if forced {
            self.may_force(player, id, seat)?;
        } else {
            self.may_sit(player, id, seat, at)?;
        }
        if self
            .entities
            .get(&id)
            .is_some_and(|entity| entity.seats.get(&seat) == Some(&player))
        {
            return Ok(Sat {
                from: Some((id, seat)),
                happenings: Vec::new(),
            });
        }
        let mut happenings = self.put_out_holder(player, id, seat);
        let from = self.leave(player);
        // A car from the streets is the player's once they take its wheel, as one they
        // brought in themselves (within their limit).
        let taken = seat == DRIVER
            && !is_ped(player)
            && self
                .entities
                .get(&id)
                // An event's own host only drives it: its script goes on with it.
                .is_some_and(|car| car.of_the_game() && car.event_host() != Some(player))
            && self.brought_by(player) < MAX_PROPOSED;
        let entity = self.entities.get_mut(&id).ok_or(Refusal::Unknown)?;
        entity.seats.insert(seat, player);
        entity.idle_since = None;
        if taken {
            entity.origin = Origin::Player(player);
            entity.orphan = Orphan::WhenAbandoned;
            entity.orphan_chosen = false;
        }
        if seat == DRIVER && entity.simulated() {
            happenings.extend(entity.hand_to(Some(player)));
        }
        self.index(&happenings);
        self.occupants.insert(
            player,
            Occupant {
                entity: id,
                seat,
                since: now,
                away: None,
            },
        );
        Ok(Sat { from, happenings })
    }

    /// Whether a forced seat may be taken: a seat there is, of an entity in the player's
    /// bucket.
    fn may_force(&self, player: PlayerId, id: EntityId, seat: i8) -> Result<(), Refusal> {
        if !(DRIVER..=MAX_SEAT).contains(&seat) {
            return Err(Refusal::Seat);
        }
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        if entity.bucket != self.bucket_of(player) {
            return Err(Refusal::Bucket);
        }
        Ok(())
    }

    /// A forced seat puts whoever had it out: what that makes happen.
    fn put_out_holder(&mut self, player: PlayerId, id: EntityId, seat: i8) -> Vec<Happening> {
        let mut happenings = Vec::new();
        if let Some(holder) = self
            .entities
            .get(&id)
            .and_then(|entity| entity.seats.get(&seat).copied())
            && holder != player
        {
            self.leave(holder);
            happenings.push(Happening::Left {
                player: holder,
                entity: id,
                seat,
            });
        }
        happenings
    }

    /// Whether `player`, at `at`, may have `seat` of `id`: the seat exists and is free (or
    /// theirs), the doors are unlocked (moving within the vehicle is allowed) and they are near.
    pub(crate) fn may_sit(
        &self,
        player: PlayerId,
        id: EntityId,
        seat: i8,
        at: Option<[f32; 3]>,
    ) -> Result<(), Refusal> {
        if !(DRIVER..=MAX_SEAT).contains(&seat) {
            return Err(Refusal::Seat);
        }
        let entity = self.entities.get(&id).ok_or(Refusal::Unknown)?;
        // An entity of another routing bucket is not in this player's world.
        if entity.bucket != self.bucket_of(player) {
            return Err(Refusal::Unknown);
        }
        // A pedestrian of the streets gives a player its seat (the player pulls it out).
        let street_ped = |holder: &PlayerId| {
            EntityId::new(holder.get())
                .and_then(|ped| self.entities.get(&ped))
                .is_some_and(Entity::ambient)
        };
        match entity.seats.get(&seat) {
            Some(holder) if *holder == player => return Ok(()),
            Some(holder) if !is_ped(player) && street_ped(holder) => {}
            Some(_) => return Err(Refusal::Taken),
            None => {}
        }
        let inside = self
            .occupants
            .get(&player)
            .is_some_and(|occupant| occupant.entity == id);
        if inside {
            // Inside a locked vehicle, a player moves among its seats but not to its wheel.
            return if entity.locked && seat == DRIVER {
                Err(Refusal::Locked)
            } else {
                Ok(())
            };
        }
        if entity.locked {
            return Err(Refusal::Locked);
        }
        if !at.is_some_and(|at| distance(at, entity.position()) <= SEAT_REACH) {
            return Err(Refusal::TooFar);
        }
        Ok(())
    }

    /// `player` gives up their seat: which one it was. Whoever simulates the entity keeps it.
    pub(crate) fn leave(&mut self, player: PlayerId) -> Option<(EntityId, i8)> {
        let occupant = self.occupants.remove(&player)?;
        if let Some(entity) = self.entities.get_mut(&occupant.entity)
            && entity.seats.get(&occupant.seat) == Some(&player)
        {
            entity.seats.remove(&occupant.seat);
        }
        Some((occupant.entity, occupant.seat))
    }

    /// What `player`'s game shows of them now: in a vehicle or not. A seated player shown in
    /// none for [`UNSEATED`] (after [`SEAT_GRACE`]) gives up their seat: which one.
    pub(crate) fn observe(
        &mut self,
        player: PlayerId,
        in_vehicle: bool,
        now: Instant,
    ) -> Option<(EntityId, i8)> {
        let occupant = self.occupants.get_mut(&player)?;
        if in_vehicle {
            occupant.away = None;
            return None;
        }
        if now.saturating_duration_since(occupant.since) < SEAT_GRACE {
            return None;
        }
        let away = *occupant.away.get_or_insert(now);
        if now.saturating_duration_since(away) >= UNSEATED {
            return self.leave(player);
        }
        None
    }
}

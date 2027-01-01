// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A round of upkeep: hand-overs, seats of players gone, pickups, doors on their way, and what leaves the world.

use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{Detail, EntityId, Kind, object_flag};

use super::*;

/// A player as the registry needs them: where they are, and whether their game is in the world
/// and heard from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Presence {
    pub id: PlayerId,
    pub position: Option<[f32; 3]>,
    pub active: bool,
}

impl Registry {
    /// Whether [`Registry::maintain`] is due.
    pub(crate) fn due(&self, now: Instant) -> bool {
        self.maintained
            .is_none_or(|at| now.saturating_duration_since(at) >= MAINTAIN_EVERY)
    }

    /// [`Registry::maintain`] is due at once: who may be shown an entity changed. A game that simulates
    /// one is sent it whatever else holds, so the simulation goes before the next view is made.
    pub(crate) fn hurry(&mut self) {
        self.maintained = None;
    }

    /// Hand entities over, give up the seats of players who are gone, bring taken pickups back,
    /// and let abandoned entities and dead peds go (after their [`Lifetimes`]; never without
    /// one). `players` is everyone on the server.
    pub(crate) fn maintain(
        &mut self,
        now: Instant,
        players: &[Presence],
        lifetimes: impl Into<Lifetimes>,
    ) -> Vec<Happening> {
        let Lifetimes {
            abandon,
            dead,
            streets,
            // The map's objects are the world's to put back (`World::maintain_map_objects`).
            map_objects: _,
        } = lifetimes.into();
        self.maintained = Some(now);
        self.forget_losses(now);
        // Who populates which cell of the streets: games whose cells changed are told.
        let mut happenings = self.streets.assign(players, &self.routing, streets);
        self.unseat_gone(players, &mut happenings);
        let silent = self.take_from_silent(now, players);
        let nearby = Nearby::new(players, &self.routing);
        let chosen = self.choose(&nearby, streets);
        let round = Round {
            now,
            players,
            nearby: &nearby,
            abandon,
            dead,
        };
        let mut removed = Vec::new();
        // Hand-overs of the streets' own are not told to the resources: there are many.
        let (mut hushed, told): (Vec<_>, Vec<_>) =
            silent.into_iter().partition(|happening| match happening {
                Happening::Simulator { entity, .. } => {
                    self.entities.get(entity).is_some_and(Entity::ambient)
                }
                _ => false,
            });
        happenings.extend(told);
        let handed = happenings.len();
        for entity in self.entities.values_mut() {
            let at = entity.position();
            if let Some(handover) = entity.hand_to(chosen.get(&entity.id).copied().flatten()) {
                if entity.of_the_game() {
                    hushed.push(handover);
                } else {
                    happenings.push(handover);
                }
            }
            let syncs = self.syncs.tally(entity.simulator);
            entity.watch.begin(now, syncs);
            entity.wait();
            if let Some(reason) = round.age(entity, at, &mut happenings) {
                removed.push((entity.id, reason));
            }
        }
        hushed.extend(happenings[handed..].iter().cloned());
        self.index(&hushed);
        let handed = self.handed(&hushed);
        if let Some(minute) = self.hands.count(&handed, now) {
            minute.say();
            self.last_minute = minute;
        }
        self.take_cleared(&mut removed);
        for (id, reason) in removed {
            happenings.extend(self.take_out(id, reason));
        }
        happenings
    }

    /// The streets' own pedestrians that stand on foot, alive, in a place a resource keeps
    /// clear leave the world with those `removed` already: each game's population would not have
    /// made them there. Never a ped a resource keeps, one of a street event, a resource's or a
    /// player's, nor anyone in a vehicle.
    fn take_cleared(&self, removed: &mut Vec<(EntityId, Removal)>) {
        if !self.streets.keeps_clear() {
            return;
        }
        let cleared: Vec<EntityId> = self
            .entities
            .values()
            .filter(|entity| entity.ambient() && entity.kind == Kind::Ped)
            .filter(|entity| !entity.dead() && !entity.kept())
            .filter(|entity| self.seat_of(holder(entity.id)).is_none())
            .filter(|entity| self.streets.kept_clear(entity.position()))
            .map(|entity| entity.id)
            .filter(|id| !removed.iter().any(|(gone, _)| gone == id))
            .collect();
        removed.extend(cleared.into_iter().map(|id| (id, Removal::Unseen)));
    }

    /// Give up the seats of players who are not in the world, or not in the vehicle's routing
    /// bucket (peds keep theirs while they exist).
    fn unseat_gone(&mut self, players: &[Presence], happenings: &mut Vec<Happening>) {
        let active = |id: PlayerId| players.iter().any(|p| p.id == id && p.active);
        let gone: Vec<PlayerId> = self
            .occupants
            .iter()
            .filter(|(holder, occupant)| {
                !is_ped(**holder)
                    && (!active(**holder)
                        || self.entities.get(&occupant.entity).is_some_and(|entity| {
                            entity.bucket != self.routing.bucket_of(**holder)
                        }))
            })
            .map(|(holder, _)| *holder)
            .collect();
        for player in gone {
            if let Some((entity, seat)) = self.leave(player) {
                happenings.push(Happening::Left {
                    player,
                    entity,
                    seat,
                });
            }
        }
    }

    /// Take an entity out of the world for `reason`: what that makes happen (who left their
    /// seat, and the removal).
    pub(crate) fn take_out(&mut self, id: EntityId, reason: Removal) -> Vec<Happening> {
        let mut happenings = Vec::new();
        // A ped's own seat goes with it.
        if let Some((vehicle, seat)) = self
            .entities
            .get(&id)
            .filter(|entity| entity.kind == Kind::Ped)
            .and_then(|_| self.seat_of(holder(id)))
        {
            happenings.push(Happening::Left {
                player: holder(id),
                entity: vehicle,
                seat,
            });
        }
        if let Some((entity, seated)) = self.remove(id) {
            for (player, seat) in seated {
                happenings.push(Happening::Left {
                    player,
                    entity: id,
                    seat,
                });
            }
            // The streets' own come and go all the time: the resources are not told.
            if !entity.of_the_game() {
                happenings.push(Happening::Removed { entity: id, reason });
            }
        } else {
            happenings.clear();
        }
        happenings
    }
}

/// What one round of [`Registry::maintain`] ages the entities by.
struct Round<'a> {
    now: Instant,
    /// Everyone on the server.
    players: &'a [Presence],
    nearby: &'a Nearby,
    /// The owner's lifetimes: of an abandoned entity, and of a dead ped or a wreck of the streets.
    abandon: Option<Duration>,
    dead: Option<Duration>,
}

impl Round<'_> {
    /// What becomes of `entity` (at `at`) this round, after its hand-over: why it leaves the
    /// world, if it does.
    fn age(
        &self,
        entity: &mut Entity,
        at: [f32; 3],
        happenings: &mut Vec<Happening>,
    ) -> Option<Removal> {
        entity.move_door(self.now);
        if let Some(reason) = self.pickup(entity, happenings) {
            return Some(reason);
        }
        if let Some(reason) = self.dead_lies(entity) {
            return Some(reason);
        }
        // Its game lost it and no other game near can take it: nobody shows it any more.
        if entity.lost_by_all() {
            return Some(Removal::Unseen);
        }
        if entity.orphan == Orphan::WithOwner
            && entity
                .owner()
                .is_some_and(|owner| !self.players.iter().any(|p| p.id == owner))
        {
            return Some(Removal::OwnerLeft);
        }
        // A running event's stay as long as it runs.
        if entity.event().is_some() {
            return None;
        }
        // The streets' own leave soon after nobody is near: each game's population would
        // have let them go.
        if entity.ambient() {
            return self.unseen(entity, at);
        }
        self.abandoned(entity, at)
    }

    /// A taken pickup comes back when its time is up; one that does not come back goes.
    fn pickup(&self, entity: &mut Entity, happenings: &mut Vec<Happening>) -> Option<Removal> {
        if let Some(taken) = entity.pickup.taken {
            match entity.pickup.respawn {
                None => return Some(Removal::Collected),
                Some(after) if self.now.saturating_duration_since(taken) >= after => {
                    entity.pickup.taken = None;
                    if let Detail::Object(object) = &mut entity.detail {
                        object.flags &= !object_flag::HIDDEN;
                    }
                    happenings.push(Happening::Respawned { entity: entity.id });
                }
                Some(_) => {}
            }
        }
        None
    }

    /// A dead ped lies there for the owner's time, unless a resource keeps it; so does a wreck
    /// of the streets.
    fn dead_lies(&self, entity: &mut Entity) -> Option<Removal> {
        if entity.dead() && (entity.kind == Kind::Ped || entity.of_the_game()) {
            let since = *entity.dead_since.get_or_insert(self.now);
            if !entity.kept()
                && self
                    .dead
                    .is_some_and(|after| self.now.saturating_duration_since(since) >= after)
            {
                return Some(Removal::Dead);
            }
        } else {
            entity.dead_since = None;
        }
        None
    }

    /// One of the streets' own nobody has been near for the streets' grace leaves the world.
    fn unseen(&self, entity: &mut Entity, at: [f32; 3]) -> Option<Removal> {
        let relevant = super::cells::relevant(entity.kind);
        let near = entity.kept()
            || entity.seats.values().any(|holder| !is_ped(*holder))
            || self.nearby.any_within(entity.bucket, at, relevant);
        if near {
            entity.idle_since = None;
        } else if self
            .now
            .saturating_duration_since(*entity.idle_since.get_or_insert(self.now))
            >= super::cells::GRACE
        {
            return Some(Removal::Unseen);
        }
        None
    }

    /// An entity nobody sits in or is near is abandoned; after the owner's time it goes, unless
    /// a resource keeps it.
    fn abandoned(&self, entity: &mut Entity, at: [f32; 3]) -> Option<Removal> {
        let used =
            !entity.seats.is_empty() || self.nearby.any_within(entity.bucket, at, RELEVANT_RADIUS);
        if used {
            entity.idle_since = None;
            return None;
        }
        let idle = *entity.idle_since.get_or_insert(self.now);
        if entity.orphan != Orphan::Keep
            && self
                .abandon
                .is_some_and(|after| self.now.saturating_duration_since(idle) >= after)
        {
            return Some(Removal::Abandoned);
        }
        None
    }
}

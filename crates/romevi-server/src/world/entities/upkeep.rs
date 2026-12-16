// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A round of upkeep: hand-overs, seats of players gone, pickups, and what leaves the world.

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
        } = lifetimes.into();
        self.maintained = Some(now);
        // Who populates which cell of the streets: games whose cells changed are told.
        let mut happenings = self.streets.assign(players, &self.routing, streets);
        let active = |id: PlayerId| players.iter().any(|p| p.id == id && p.active);
        // Seats of players who are not in the world, or not in the vehicle's routing bucket
        // (peds keep theirs while they exist).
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
        let nearby = Nearby::new(players, &self.routing);
        let chosen = self.choose(&nearby, streets);
        let mut removed = Vec::new();
        // Hand-overs of the streets' own are not told to the resources: there are many.
        let mut hushed = Vec::new();
        let handed = happenings.len();
        for entity in self.entities.values_mut() {
            let at = entity.position();
            if let Some(handover) = entity.hand_to(chosen.get(&entity.id).copied().flatten()) {
                if entity.ambient() {
                    hushed.push(handover);
                } else {
                    happenings.push(handover);
                }
            }
            // A taken pickup comes back when its time is up; one that does not come back goes.
            if let Some(taken) = entity.pickup.taken {
                match entity.pickup.respawn {
                    None => {
                        removed.push((entity.id, Removal::Collected));
                        continue;
                    }
                    Some(after) if now.saturating_duration_since(taken) >= after => {
                        entity.pickup.taken = None;
                        if let Detail::Object(object) = &mut entity.detail {
                            object.flags &= !object_flag::HIDDEN;
                        }
                        happenings.push(Happening::Respawned { entity: entity.id });
                    }
                    Some(_) => {}
                }
            }
            // A dead ped lies there for the owner's time, unless a resource keeps it; so does a
            // wreck of the streets.
            if entity.dead() && (entity.kind == Kind::Ped || entity.ambient()) {
                let since = *entity.dead_since.get_or_insert(now);
                if !entity.kept()
                    && dead.is_some_and(|after| now.saturating_duration_since(since) >= after)
                {
                    removed.push((entity.id, Removal::Dead));
                    continue;
                }
            } else {
                entity.dead_since = None;
            }
            if entity.orphan == Orphan::WithOwner
                && entity
                    .owner()
                    .is_some_and(|owner| !players.iter().any(|p| p.id == owner))
            {
                removed.push((entity.id, Removal::OwnerLeft));
                continue;
            }
            // The streets' own leave soon after nobody is near: each game's population would
            // have let them go.
            if entity.ambient() {
                let relevant = crate::streets::relevant(entity.kind);
                let near = entity.kept()
                    || entity.seats.values().any(|holder| !is_ped(*holder))
                    || nearby.any_within(entity.bucket, at, relevant);
                if near {
                    entity.idle_since = None;
                } else if now.saturating_duration_since(*entity.idle_since.get_or_insert(now))
                    >= crate::streets::GRACE
                {
                    removed.push((entity.id, Removal::Unseen));
                }
                continue;
            }
            let used =
                !entity.seats.is_empty() || nearby.any_within(entity.bucket, at, RELEVANT_RADIUS);
            if used {
                entity.idle_since = None;
                continue;
            }
            let idle = *entity.idle_since.get_or_insert(now);
            if entity.orphan != Orphan::Keep
                && abandon.is_some_and(|after| now.saturating_duration_since(idle) >= after)
            {
                removed.push((entity.id, Removal::Abandoned));
            }
        }
        hushed.extend(happenings[handed..].iter().cloned());
        self.index(&hushed);
        for (id, reason) in removed {
            happenings.extend(self.take_out(id, reason));
        }
        happenings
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
            if !entity.ambient() {
                happenings.push(Happening::Removed { entity: id, reason });
            }
        } else {
            happenings.clear();
        }
        happenings
    }
}

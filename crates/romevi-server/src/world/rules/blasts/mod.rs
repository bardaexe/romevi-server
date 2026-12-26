// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The blast referee (`crate::world::blasts` holds the rules, the book and the orders): claims
//! are judged here (`claims`), and what was decided is ordered to the games in range and told
//! to resources (`effects`).
mod causes;
#[cfg(test)]
mod causes_tests;
mod claims;
mod effects;
pub(crate) mod lasting;
#[cfg(test)]
mod lasting_tests;

use romevi_session::blast::Refusal;
use romevi_session::entity::{EntityId, Kind};
use romevi_session::{Error, PlayerId};

use crate::world::blasts::ClaimRules;
use crate::world::roster::{Requester, Sight};
use crate::world::{Moment, World};

/// An explosion the server decided.
struct Boom {
    at: [f32; 3],
    kind: u32,
    scale: f32,
    attacker: Option<PlayerId>,
    weapon: u32,
    /// The server's id of the launch it ends; 0 for none.
    projectile: u64,
    vehicle: Option<u64>,
    /// The server's time distances are judged at.
    seen: u32,
    /// The routing bucket it went off in.
    bucket: u32,
}

/// What a blast decision needs of the moment: the moment, the hit-rewind window (ms) a claim is
/// judged with, the owner's rules of what a game may report, and the settings of sight (an
/// explosion's damage takes cover into account).
#[derive(Clone, Copy)]
pub(crate) struct Timing {
    pub(crate) moment: Moment,
    pub(crate) window: u32,
    pub(crate) claims: ClaimRules,
    pub(crate) sight: crate::world::sight::Settings,
}

impl<L: Sight> World<L> {
    /// Whether `id` is in the server's world (its seat taken, its game in the world, spawned
    /// where the server spawns) and no spectator: a spectator's parked body neither sets off
    /// nor takes explosions and fires.
    fn blast_in_world(&self, id: PlayerId, requires_spawn: bool) -> bool {
        !self.spectating(id)
            && self.seats.get(&id).is_some_and(|seat| {
                seat.left.is_none()
                    && seat.loaded == Some(self.world_epoch)
                    && (!requires_spawn || seat.spawned)
            })
    }

    /// Where `id` is now, when in the world.
    fn blast_place(&self, id: PlayerId, requires_spawn: bool) -> Option<[f32; 3]> {
        self.pose(id)
            .filter(|_| self.blast_in_world(id, requires_spawn))
            .map(|pose| pose.position())
    }

    /// Where `id` is now, when in the world and alive.
    fn blast_alive(&self, id: PlayerId, requires_spawn: bool) -> Option<[f32; 3]> {
        self.blast_place(id, requires_spawn)
            .filter(|_| self.seats.get(&id).is_some_and(|s| !s.standing.dead()))
    }

    /// The routing bucket `id` is in; bucket 0 for nobody.
    fn blast_bucket(&self, id: Option<PlayerId>) -> u32 {
        id.map_or(0, |id| self.entities.routing.bucket_of(id))
    }

    /// The games in the world of routing bucket `bucket` near `at` by `near`, but `except`'s.
    fn blast_audience(
        &self,
        bucket: u32,
        except: Option<PlayerId>,
        requires_spawn: bool,
        near: impl Fn([f32; 3]) -> bool,
    ) -> Vec<PlayerId> {
        self.seats
            .keys()
            .copied()
            .filter(|id| Some(*id) != except)
            .filter(|id| self.entities.routing.bucket_of(*id) == bucket)
            .filter(|id| self.blast_place(*id, requires_spawn).is_some_and(&near))
            .collect()
    }

    /// The claimer's seat on this connection, and a claim within the rate.
    fn blast_claimer(&mut self, member: &Requester, moment: Moment) -> Result<(), Error> {
        let World { seats, blasts, .. } = self;
        seats
            .get(&member.id)
            .filter(|seat| seat.held_by(member))
            .ok_or(Error::Key)?;
        blasts.prune(|id| seats.contains_key(&id));
        if blasts.claim(member.id, moment.now) {
            Ok(())
        } else {
            Err(Error::Rate)
        }
    }

    /// The shared vehicle a game says exploded or caught fire, by the registry (phase 2): it
    /// exists, is a vehicle, `claimer`'s game simulates it and a resource did not make it
    /// fireproof or invincible. Its health and wreck are that game's word.
    fn vehicle_claim(&self, claimer: PlayerId, vehicle: u64) -> Result<EntityId, Refusal> {
        EntityId::new(vehicle)
            .and_then(|id| self.entities.get(id))
            .filter(|entity| entity.kind == Kind::Vehicle && entity.simulator == Some(claimer))
            .filter(|entity| {
                let decided = entity.detail.vehicle_detail();
                !decided.fireproof && !decided.invincible
            })
            .map(|entity| entity.id)
            .ok_or(Refusal::Vehicle)
    }
}

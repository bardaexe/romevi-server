// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The blast referee's side of the hub (`world::blasts` holds the rules, the book and the
//! orders): claims are judged here (`claims`), and what was decided is ordered to the games in
//! range and told to resources (`effects`).
mod claims;
mod effects;
#[cfg(test)]
mod tests;

use std::time::Instant;

use romevi_session::blast::Refusal;
use romevi_session::entity::{EntityId, Kind};
use romevi_session::{Error, PlayerId};

use crate::app::{Hub, Lobby, Requester};
use crate::world::blasts::Book;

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

/// What a decision needs of the moment.
#[derive(Clone, Copy)]
struct Moment {
    now: Instant,
    clock: u32,
    window: u32,
}

impl Hub {
    /// Whether `id` is in the server's world (its seat taken, its game in the world, spawned
    /// where the server spawns).
    fn blast_in_world(&self, lobby: &Lobby, id: PlayerId) -> bool {
        let requires_spawn = self.requires_spawn();
        lobby.seats.get(&id).is_some_and(|seat| {
            seat.left.is_none()
                && seat.loaded == Some(lobby.world_epoch)
                && (!requires_spawn || seat.spawned)
        })
    }

    /// Where `id` is now, when in the world.
    fn blast_place(&self, lobby: &Lobby, id: PlayerId) -> Option<[f32; 3]> {
        lobby
            .pose(id)
            .filter(|_| self.blast_in_world(lobby, id))
            .map(|pose| pose.position())
    }

    /// Where `id` is now, when in the world and alive.
    fn blast_alive(&self, lobby: &Lobby, id: PlayerId) -> Option<[f32; 3]> {
        self.blast_place(lobby, id)
            .filter(|_| lobby.seats.get(&id).is_some_and(|s| !s.standing.dead()))
    }

    /// The routing bucket `id` is in; bucket 0 for nobody.
    fn blast_bucket(lobby: &Lobby, id: Option<PlayerId>) -> u32 {
        id.map_or(0, |id| lobby.entities.routing.bucket_of(id))
    }

    /// The games in the world of routing bucket `bucket` near `at` by `near`, but `except`'s.
    fn blast_audience(
        &self,
        lobby: &Lobby,
        bucket: u32,
        except: Option<PlayerId>,
        near: impl Fn([f32; 3]) -> bool,
    ) -> Vec<PlayerId> {
        lobby
            .seats
            .keys()
            .copied()
            .filter(|id| Some(*id) != except)
            .filter(|id| lobby.entities.routing.bucket_of(*id) == bucket)
            .filter(|id| self.blast_place(lobby, *id).is_some_and(&near))
            .collect()
    }

    fn blast_moment(&self) -> Moment {
        let moment = self.moment();
        Moment {
            now: moment.now,
            clock: moment.clock,
            window: self.rewind_window(),
        }
    }

    /// The claimer's seat on this connection, and a claim within the rate.
    fn blast_claimer(
        &self,
        lobby: &Lobby,
        book: &mut Book,
        member: &Requester,
        now: Instant,
    ) -> Result<(), Error> {
        lobby
            .seats
            .get(&member.id)
            .filter(|seat| seat.connection == member.connection && seat.left.is_none())
            .ok_or(Error::Key)?;
        book.prune(|id| lobby.seats.contains_key(&id));
        if book.claim(member.id, now) {
            Ok(())
        } else {
            Err(Error::Rate)
        }
    }
}

/// The shared vehicle a game says exploded or caught fire, by the registry (phase 2): it exists,
/// is a vehicle, and `claimer`'s game simulates it. Its health and wreck are that game's word.
fn vehicle_claim(lobby: &Lobby, claimer: PlayerId, vehicle: u64) -> Result<EntityId, Refusal> {
    EntityId::new(vehicle)
        .and_then(|id| lobby.entities.get(id))
        .filter(|entity| entity.kind == Kind::Vehicle && entity.simulator == Some(claimer))
        .map(|entity| entity.id)
        .ok_or(Refusal::Vehicle)
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Spectators (`crate::world::spectators` keeps who follows what): a resource makes a player a
//! spectator, moves their feed or lets them go, and their game is ordered to
//! (`Order::Spectate`). While they spectate, their view and the body poses they are sent follow
//! the feed, the others are not shown their parked body, and every rule that picks a game near
//! a place leaves them out: who simulates a shared entity (a ped one game culled included), who
//! populates the streets, whose proposals, seats and pickups are taken, the fights, and the
//! explosions and fires (none comes from their game, none hurts them).
use romevi_session::order::{Order, Spectate};
use romevi_session::{PlayerId, Transform};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::spectators::{Feed, Refused};

impl<L> World<L> {
    /// `player:Spectate` from `owner`: player `id` watches `feed` from now. A player who was no
    /// spectator leaves their vehicle first. Refused for a player not in the world, a player or
    /// entity to follow that is not here, in another bucket, the player themselves or a
    /// spectator, and while another resource holds them.
    pub(crate) fn spectate(
        &mut self,
        id: PlayerId,
        owner: &str,
        feed: Feed,
        requires_spawn: bool,
    ) -> Result<Decisions, Refused> {
        if !self.seats.contains_key(&id) {
            return Err(Refused::Gone);
        }
        if !self.in_world(id, requires_spawn) {
            return Err(Refused::NotSpawned);
        }
        let at = self.follow(id, feed)?;
        let fresh = self.spectators.set(id, owner, (feed, at))?;
        let mut decisions = Decisions::default();
        if fresh && let Some((vehicle, _)) = self.entities.seat_of(id) {
            decisions.extend(
                self.take_out_of_vehicle(id, vehicle, false)
                    .unwrap_or_default(),
            );
        }
        decisions.order([id], &Order::Spectate(told(feed, at)));
        Ok(decisions)
    }

    /// `player:StopSpectating` from `owner`: the camera and the body are player `id`'s again.
    /// Nothing is decided for one who is no spectator.
    pub(crate) fn stop_spectating(
        &mut self,
        id: PlayerId,
        owner: &str,
    ) -> Result<Decisions, Refused> {
        let mut decisions = Decisions::default();
        if self.spectators.stop(id, owner)? {
            decisions.order([id], &Order::Spectate(Spectate::default()));
        }
        Ok(decisions)
    }

    /// Resource `owner` stopped: its spectators are let go.
    pub(crate) fn spectators_stopped(&mut self, owner: &str) -> Decisions {
        let mut decisions = Decisions::default();
        let held = self.spectators.stopped(owner);
        decisions.order(held, &Order::Spectate(Spectate::default()));
        decisions
    }

    /// Where `feed` is now for spectator `id`: refused when it cannot be followed.
    fn follow(&self, id: PlayerId, feed: Feed) -> Result<[f32; 3], Refused> {
        let bucket = self.entities.routing.bucket_of(id);
        match feed {
            Feed::Point { at, .. } => Ok(at),
            Feed::Player(other) => {
                if other == id || self.spectators.is(other) {
                    return Err(Refused::Unwatchable);
                }
                if !self.players.contains_key(&other) {
                    return Err(Refused::Gone);
                }
                if self.entities.routing.bucket_of(other) != bucket {
                    return Err(Refused::Bucket);
                }
                // One with no pose yet is waited for where the spectator is.
                let pose = self.pose(other).or_else(|| self.pose(id));
                Ok(pose.map_or([0.0; 3], |pose| pose.position()))
            }
            Feed::Entity(entity) => {
                let entity = self.entities.get(entity).ok_or(Refused::Gone)?;
                if entity.bucket != bucket {
                    return Err(Refused::Bucket);
                }
                Ok(entity.position())
            }
        }
    }

    /// Player `id` is held above by the camera over the sky, which looks at `at` (none: at their own
    /// place), or no longer (`above` false): out of the world as a spectator is, out of their vehicle
    /// first.
    pub(crate) fn held_above(
        &mut self,
        id: PlayerId,
        above: bool,
        at: Option<[f32; 3]>,
    ) -> Decisions {
        let mut decisions = Decisions::default();
        if !above {
            self.spectators.lower(id);
            return decisions;
        }
        if !self.seats.contains_key(&id) {
            return decisions;
        }
        let fresh = self.spectators.lift(id, at);
        if fresh && let Some((vehicle, _)) = self.entities.seat_of(id) {
            decisions.extend(
                self.take_out_of_vehicle(id, vehicle, false)
                    .unwrap_or_default(),
            );
        }
        decisions
    }

    /// Whether a resource made player `id` a spectator (`player:IsSpectating`).
    pub(crate) fn watches(&self, id: PlayerId) -> bool {
        self.spectators.get(id).is_some()
    }

    /// Whether player `id` is out of the world: a spectator now, or held above.
    pub(crate) fn spectating(&self, id: PlayerId) -> bool {
        self.spectators.is(id)
    }

    /// Where spectator `id`'s feed is now: what they are followed by, the place a followed
    /// player or entity is, or where it was last found once it is gone. None for one who is no
    /// spectator.
    pub(crate) fn feed_at(&self, id: PlayerId) -> Option<[f32; 3]> {
        if let Some(at) = self.spectators.above(id) {
            return at.or_else(|| self.pose(id).map(|pose| pose.position()));
        }
        let spectator = self.spectators.get(id)?;
        let now = match spectator.feed {
            Feed::Point { at, .. } => Some(at),
            Feed::Player(other) => self.pose(other).map(|pose| pose.position()),
            Feed::Entity(entity) => self.entities.get(entity).map(|entity| entity.position()),
        };
        Some(now.unwrap_or(spectator.at))
    }

    /// Where player `id`'s view is made from: their feed while they spectate, else their pose.
    pub(crate) fn viewpoint(&self, id: PlayerId) -> Option<Transform> {
        match self.feed_at(id) {
            Some(at) => Transform::new(at, 0.0).ok(),
            None => self.pose(id),
        }
    }

    /// Spectator `id`'s feed was looked for: where it is now is kept, for when it is gone.
    pub(crate) fn keep_feed(&mut self, id: PlayerId) {
        if let Some(at) = self.feed_at(id) {
            self.spectators.found(id, at);
        }
    }
}

/// The order that tells a spectator's game what its feed follows, found at `at` now.
fn told(feed: Feed, at: [f32; 3]) -> Spectate {
    let mut order = Spectate {
        on: true,
        at,
        ..Spectate::default()
    };
    match feed {
        Feed::Point { look, .. } => order.look = look,
        Feed::Player(other) => order.player = other.get(),
        Feed::Entity(entity) => order.entity = entity.get(),
    }
    order
}

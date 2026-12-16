// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets: worlds side by side on one server.
//!
//! - **Bucket 0** is the default world: every player starts there, and it never closes. Any
//!   other bucket (a `u32`) is open as soon as a player or an entity is put in it, or a resource
//!   sets one of its settings.
//! - **Everything is per bucket.** A player is sent only the players of their bucket (`views`)
//!   and hears only their voices (`voice`); a vehicle, ped or object is in one bucket, seen,
//!   simulated, sat in and taken only by players in it (`entities`, `props`); each bucket has its
//!   own street cells (`streets`); hits, explosions and fire reach only within a bucket
//!   (`referee`, `blasts`).
//! - **Time and weather.** Bucket 0 follows the server's (`world`: its clock, and
//!   `world_weather`). Another bucket starts with bucket 0's of that moment and runs its own from
//!   then on, which a resource sets, freezes or changes. Every game is sent its bucket's in
//!   `romevi:world`, which carries `bucket` and `frozen` when they are not 0 and false.
//! - **Population**, on in every bucket unless a resource turns it off. Off, the bucket's games
//!   are told their streets are empty and given no cells (so each removes what its own population
//!   had made, never what the server or a resource made), and their densities are 0; the
//!   bucket's street entities leave the world at once.
//! - **Lockdown** (entity lockdown): what the games in a bucket may bring into the world.
//!   `inactive` (the default) anything; `relaxed` no vehicle of their own (`vehicle.propose`);
//!   `strict` not that, nor their streets' population (`street.propose`). Both are refused as a
//!   resource's refusal.
//! - **Closing.** `DeleteRoutingBucket` closes a bucket: its players go to bucket 0, its entities
//!   (its street population with them) leave the world, its settings are forgotten, and resources
//!   hear `routingBucketClosed`. A bucket no player has been in for `routing_bucket_idle_seconds`
//!   ([`DEFAULT_IDLE`] when not set; 0: never) closes the same way. A resource stopping closes
//!   none.
//! - **Moving a player.** They leave their seat (their game is ordered out), what their game
//!   simulates goes to others, their burn ends, and their game is sent its new bucket's
//!   `romevi:world` at once. Its views then drop the old bucket's players and entities and bring
//!   the new one's, as they do for anything out of range.

use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use serde_json::json;

use crate::app::{Hub, Lobby};
use crate::world::decisions::Decisions;
use crate::world::entities::{Happening, Refusal, Removal};
use crate::world::routing::{Lockdown, Place, Sky};

/// How long a bucket nobody is in stays open, unless the owner sets
/// `routing_bucket_idle_seconds`.
pub(crate) const DEFAULT_IDLE: Duration = Duration::from_secs(300);

impl Hub {
    /// Bucket 0's sky now: the server's clock and weather.
    pub(crate) fn zero_sky(&self) -> Sky {
        self.world
            .get()
            .map_or(Sky::NOON, crate::world::Service::sky)
    }

    /// How long a bucket nobody is in stays open: `routing_bucket_idle_seconds`, 300 when not
    /// set; none (0) for ever.
    pub(crate) fn bucket_idle(&self) -> Option<Duration> {
        self.seconds("routing_bucket_idle_seconds", DEFAULT_IDLE)
    }

    /// What `player`'s game is sent of their bucket, and what tells it apart from before.
    pub(crate) fn place_of(&self, player: PlayerId) -> (Place, (u32, u64)) {
        let zero = self.zero_sky();
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let routing = &lobby.entities.routing;
        let bucket = routing.bucket_of(player);
        (
            routing.place(bucket, zero, std::time::Instant::now()),
            (bucket, routing.revision(bucket)),
        )
    }

    /// Have these players' push streams send `romevi:world` again now.
    pub(crate) fn wake_world(&self, players: impl IntoIterator<Item = PlayerId>) {
        if let Ok(streams) = self.streams.lock() {
            for player in players {
                if let Some((_, stream)) = streams.get(&player) {
                    let _ = stream.send(crate::world::decisions::Outgoing::World);
                }
            }
        }
    }

    /// The bucket `player` is in; none when no such player is here.
    pub(crate) fn player_bucket(&self, player: PlayerId) -> Option<u32> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .players
            .contains_key(&player)
            .then(|| lobby.entities.routing.bucket_of(player))
    }

    /// `SetPlayerRoutingBucket`: whether such a player is here.
    pub(crate) fn set_player_bucket(&self, player: PlayerId, bucket: u32) -> bool {
        let (zero, now) = (self.zero_sky(), Instant::now());
        let mut decisions = Decisions::default();
        let moved = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if !lobby.players.contains_key(&player) {
                return false;
            }
            self.move_player(&mut lobby, player, bucket, (zero, now), &mut decisions)
        };
        self.send(decisions);
        if moved {
            self.wake_world([player]);
        }
        true
    }

    /// Move `player` to `bucket` under the world's lock: out of their seat, what their game
    /// simulates handed over, their burn ended. Whether they were in another bucket.
    fn move_player(
        &self,
        lobby: &mut Lobby,
        player: PlayerId,
        bucket: u32,
        (zero, now): (Sky, Instant),
        decisions: &mut Decisions,
    ) -> bool {
        let from = lobby.entities.routing.bucket_of(player);
        if from == bucket {
            return false;
        }
        let mut happenings = Vec::new();
        if let Some((entity, seat)) = lobby.entities.leave(player) {
            if let Some(order) = crate::world::vehicles::seat_order(entity, None) {
                decisions.order([player], &order);
            }
            happenings.push(Happening::Left {
                player,
                entity,
                seat,
            });
        }
        for id in lobby.entities.simulated_by(player) {
            let ambient = lobby.entities.get(id).is_some_and(|e| e.ambient());
            if let Some(handover) = lobby.entities.hand(id, None)
                && !ambient
            {
                happenings.push(handover);
            }
        }
        lobby.entities.routing.put(player, bucket, zero, now);
        self.blasts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .moved(player);
        crate::app::ops::happenings::told(happenings, decisions);
        debug!(
            "player",
            "{} is in routing bucket {bucket} now (was {from}) · #{}",
            lobby.name(player),
            player.get()
        );
        true
    }

    /// The bucket entity `id` is in.
    pub(crate) fn entity_bucket(&self, id: EntityId) -> Option<u32> {
        self.with_entity(id, |entity| entity.bucket)
    }

    /// `SetEntityRoutingBucket` for a vehicle, ped or object: whoever sits in it gets out (a
    /// player's game is ordered to), a ped leaves its seat, and a game of the new bucket takes
    /// it up.
    pub(crate) fn set_entity_bucket(&self, id: EntityId, bucket: u32) -> Result<(), Refusal> {
        let (zero, now) = (self.zero_sky(), Instant::now());
        let mut decisions = Decisions::default();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            if lobby.entities.get(id).is_none() {
                return Err(Refusal::Unknown);
            }
            lobby.entities.routing.open(bucket, zero, now);
            let happenings = lobby.entities.move_entity(id, bucket)?;
            for happening in &happenings {
                if let Happening::Left { player, entity, .. } = happening
                    && !crate::world::entities::is_ped(*player)
                    && let Some(order) = crate::world::vehicles::seat_order(*entity, None)
                {
                    decisions.order([*player], &order);
                }
            }
            crate::app::ops::happenings::told(happenings, &mut decisions);
        }
        self.send(decisions);
        Ok(())
    }

    /// The players in `bucket`, by id.
    pub(crate) fn players_in_bucket(&self, bucket: u32) -> Vec<PlayerId> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .players
            .keys()
            .copied()
            .filter(|id| lobby.entities.routing.bucket_of(*id) == bucket)
            .collect()
    }

    /// The open buckets: 0, and every other a player or entity is in or a resource set.
    pub(crate) fn open_buckets(&self) -> Vec<u32> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.routing.open_buckets()
    }

    /// `bucket`'s time and weather now.
    pub(crate) fn bucket_sky(&self, bucket: u32) -> Sky {
        let zero = self.zero_sky();
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.routing.sky(bucket, zero, Instant::now())
    }

    /// Change one of `bucket`'s settings with `edit` (given bucket 0's sky and the time), then
    /// have its games sent the bucket's `romevi:world`. False when `edit` refused.
    fn change_bucket(
        &self,
        bucket: u32,
        edit: impl FnOnce(&mut Lobby, Sky, Instant) -> bool,
    ) -> bool {
        let (zero, now) = (self.zero_sky(), Instant::now());
        let changed = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            edit(&mut lobby, zero, now)
        };
        if changed {
            self.wake_world(self.players_in_bucket(bucket));
        }
        changed
    }

    /// `SetRoutingBucketPopulationEnabled`. Off, the bucket's street entities leave the world now.
    pub(crate) fn set_bucket_population(&self, bucket: u32, on: bool) {
        let mut happenings = Vec::new();
        self.change_bucket(bucket, |lobby, zero, now| {
            let changed = lobby.entities.routing.set_population(bucket, on, zero, now);
            if changed && !on {
                let streets: Vec<EntityId> = lobby
                    .entities
                    .all()
                    .filter(|e| e.bucket == bucket && e.ambient())
                    .map(|e| e.id)
                    .collect();
                for id in streets {
                    happenings.extend(lobby.entities.take_out(id, Removal::Unseen));
                }
            }
            changed
        });
        if !happenings.is_empty() {
            let mut decisions = Decisions::default();
            crate::app::ops::happenings::told(happenings, &mut decisions);
            self.send(decisions);
        }
    }

    /// `SetRoutingBucketEntityLockdownMode`.
    pub(crate) fn set_bucket_lockdown(&self, bucket: u32, mode: Lockdown) {
        let (zero, now) = (self.zero_sky(), Instant::now());
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby.entities.routing.set_lockdown(bucket, mode, zero, now);
        debug!(
            "resource",
            "routing bucket {bucket}'s entity lockdown is {} now",
            mode.name()
        );
    }

    /// `SetRoutingBucketTime`: seconds after midnight. Refused for bucket 0.
    pub(crate) fn set_bucket_time(&self, bucket: u32, seconds: u32) -> Result<(), &'static str> {
        self.change_bucket(bucket, |lobby, zero, now| {
            lobby.entities.routing.set_time(bucket, seconds, zero, now)
        })
        .then_some(())
        .ok_or(ZERO_FOLLOWS)
    }

    /// `FreezeRoutingBucketTime`. Refused for bucket 0.
    pub(crate) fn freeze_bucket_time(&self, bucket: u32, frozen: bool) -> Result<(), &'static str> {
        self.change_bucket(bucket, |lobby, zero, now| {
            lobby.entities.routing.freeze(bucket, frozen, zero, now)
        })
        .then_some(())
        .ok_or(ZERO_FOLLOWS)
    }

    /// `SetRoutingBucketWeather`. Refused for bucket 0.
    pub(crate) fn set_bucket_weather(&self, bucket: u32, weather: u32) -> Result<(), &'static str> {
        self.change_bucket(bucket, |lobby, zero, now| {
            lobby
                .entities
                .routing
                .set_weather(bucket, weather, zero, now)
        })
        .then_some(())
        .ok_or(ZERO_FOLLOWS)
    }

    /// `DeleteRoutingBucket`: whether it was open. Refused for bucket 0.
    pub(crate) fn delete_bucket(&self, bucket: u32) -> Result<bool, &'static str> {
        if bucket == 0 {
            return Err("bucket 0 is the default world: it cannot be deleted");
        }
        let (zero, now) = (self.zero_sky(), Instant::now());
        let mut decisions = Decisions::default();
        let (open, moved) = {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            let open = lobby.entities.routing.is_open(bucket);
            let moved = self.close_bucket(&mut lobby, bucket, (zero, now), &mut decisions);
            (open, moved)
        };
        if open {
            info!("resource", "routing bucket {bucket} was deleted");
        }
        self.send(decisions);
        self.wake_world(moved);
        Ok(open)
    }

    /// Close the buckets no player has been in for `routing_bucket_idle_seconds`, at `now`.
    pub(crate) fn close_idle_buckets(&self, now: Instant) {
        let after = self.bucket_idle();
        let zero = self.zero_sky();
        let mut decisions = Decisions::default();
        let mut moved = Vec::new();
        {
            let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            for bucket in lobby.entities.routing.idle(now, after) {
                info!(
                    "resource",
                    "routing bucket {bucket} closed: no player was in it for {} s",
                    after.map_or(0, |after| after.as_secs())
                );
                moved.extend(self.close_bucket(&mut lobby, bucket, (zero, now), &mut decisions));
            }
        }
        self.send(decisions);
        self.wake_world(moved);
    }

    /// Close `bucket` under the world's lock: its players to bucket 0, its entities out of the
    /// world, its settings forgotten, and resources told (`routingBucketClosed`) when it was
    /// open. The players moved.
    fn close_bucket(
        &self,
        lobby: &mut Lobby,
        bucket: u32,
        moment: (Sky, Instant),
        decisions: &mut Decisions,
    ) -> Vec<PlayerId> {
        let members: Vec<PlayerId> = lobby
            .players
            .keys()
            .copied()
            .filter(|id| lobby.entities.routing.bucket_of(*id) == bucket)
            .collect();
        for player in &members {
            self.move_player(lobby, *player, 0, moment, decisions);
        }
        let inside: Vec<EntityId> = lobby
            .entities
            .all()
            .filter(|e| e.bucket == bucket)
            .map(|e| e.id)
            .collect();
        let mut happenings = Vec::new();
        for id in inside {
            happenings.extend(lobby.entities.take_out(id, Removal::BucketClosed));
        }
        crate::app::ops::happenings::told(happenings, decisions);
        if lobby.entities.routing.close(bucket)
            && let Ok(event) = Event::new("routingBucketClosed", vec![json!(bucket)])
        {
            decisions.resources.push((0, event));
        }
        members
    }
}

/// Why a time or weather is refused for bucket 0.
const ZERO_FOLLOWS: &str =
    "bucket 0 follows the server's time and weather (world_weather): set another bucket's";

#[cfg(test)]
mod tests;

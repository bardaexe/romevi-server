// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets, the server's side (`world::buckets` and `world::routing` hold the rules, and
//! the `World` methods in `world::rules::buckets` decide): each call is given bucket 0's sky,
//! which the world database keeps, and the time.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use crate::app::Hub;
use crate::world::buckets::DEFAULT_IDLE;
use crate::world::entities::Refusal;
use crate::world::routing::{Lockdown, Place, Sky};

impl Hub {
    /// Bucket 0's sky now: the server's clock and weather.
    pub(crate) fn zero_sky(&self) -> Sky {
        let wall = crate::app::hub::wall_clock();
        self.world_store
            .get()
            .map_or(Sky::NOON, |store| store.sky(wall))
    }

    /// How long a bucket nobody is in stays open: `routing_bucket_idle_seconds`, 300 when not
    /// set; none (0) for ever.
    pub(crate) fn bucket_idle(&self) -> Option<Duration> {
        self.seconds("routing_bucket_idle_seconds", DEFAULT_IDLE)
    }

    /// Bucket 0's sky and the time: what a bucket's rule is given.
    fn sky_now(&self) -> (Sky, Instant) {
        (self.zero_sky(), Instant::now())
    }

    /// What `player`'s game is sent of their bucket, and what tells it apart from before.
    pub(crate) fn place_of(&self, player: PlayerId) -> (Place, (u32, u64)) {
        let sky = self.sky_now();
        self.world(|world| world.place_of(player, sky))
    }

    /// The bucket `player` is in; none when no such player is here.
    pub(crate) fn player_bucket(&self, player: PlayerId) -> Option<u32> {
        self.world(|world| world.player_bucket(player))
    }

    /// `SetPlayerRoutingBucket`: whether such a player is here.
    pub(crate) fn set_player_bucket(&self, player: PlayerId, bucket: u32) -> bool {
        let sky = self.sky_now();
        self.decide(|world| world.set_player_bucket(player, bucket, sky).ok_or(()))
            .is_ok()
    }

    /// The bucket entity `id` is in.
    pub(crate) fn entity_bucket(&self, id: EntityId) -> Option<u32> {
        self.with_entity(id, |entity| entity.bucket)
    }

    /// `SetEntityRoutingBucket` for a vehicle, ped or object.
    pub(crate) fn set_entity_bucket(&self, id: EntityId, bucket: u32) -> Result<(), Refusal> {
        let sky = self.sky_now();
        self.decide(|world| world.set_entity_bucket(id, bucket, sky))
    }

    /// The players in `bucket`, by id.
    pub(crate) fn players_in_bucket(&self, bucket: u32) -> Vec<PlayerId> {
        self.world(|world| world.players_in_bucket(bucket))
    }

    /// The open buckets: 0, and every other a player or entity is in or a resource set.
    pub(crate) fn open_buckets(&self) -> Vec<u32> {
        self.world(|world| world.entities.routing.open_buckets())
    }

    /// `bucket`'s time and weather now.
    pub(crate) fn bucket_sky(&self, bucket: u32) -> Sky {
        let zero = self.zero_sky();
        self.world(|world| world.entities.routing.sky(bucket, zero, Instant::now()))
    }

    /// `SetRoutingBucketPopulationEnabled`.
    pub(crate) fn set_bucket_population(&self, bucket: u32, on: bool) {
        let sky = self.sky_now();
        let decisions = self.world(|world| world.set_bucket_population(bucket, on, sky));
        self.dispatch(decisions);
    }

    /// `SetRoutingBucketEntityLockdownMode`.
    pub(crate) fn set_bucket_lockdown(&self, bucket: u32, mode: Lockdown) {
        let sky = self.sky_now();
        self.world(|world| world.set_bucket_lockdown(bucket, mode, sky));
    }

    /// `SetRoutingBucketTime`: seconds after midnight. Refused for bucket 0.
    pub(crate) fn set_bucket_time(&self, bucket: u32, seconds: u32) -> Result<(), &'static str> {
        let sky = self.sky_now();
        self.decide(|world| world.set_bucket_time(bucket, seconds, sky))
    }

    /// `FreezeRoutingBucketTime`. Refused for bucket 0.
    pub(crate) fn freeze_bucket_time(&self, bucket: u32, frozen: bool) -> Result<(), &'static str> {
        let sky = self.sky_now();
        self.decide(|world| world.freeze_bucket_time(bucket, frozen, sky))
    }

    /// `SetRoutingBucketWeather`. Refused for bucket 0.
    pub(crate) fn set_bucket_weather(&self, bucket: u32, weather: u32) -> Result<(), &'static str> {
        let sky = self.sky_now();
        self.decide(|world| world.set_bucket_weather(bucket, weather, sky))
    }

    /// `DeleteRoutingBucket`: whether it was open. Refused for bucket 0.
    pub(crate) fn delete_bucket(&self, bucket: u32) -> Result<bool, &'static str> {
        let sky = self.sky_now();
        self.decide_returning(|world| world.delete_bucket(bucket, sky))
    }

    /// Close the buckets no player has been in for `routing_bucket_idle_seconds`, at `now`.
    pub(crate) fn close_idle_buckets(&self, now: Instant) {
        let (after, zero) = (self.bucket_idle(), self.zero_sky());
        let decisions = self.world(|world| world.close_idle_buckets(after, (zero, now)));
        self.dispatch(decisions);
    }
}

#[cfg(test)]
mod tests;

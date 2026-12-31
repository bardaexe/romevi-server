// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets, the server's side (`world::buckets` and `world::routing` hold the rules, and
//! the `World` methods in `world::rules::buckets` decide): each call is given bucket 0's sky,
//! which the world database keeps, and the time; a change to a bucket's sky also who has bucket
//! 0's (`resources_set_weather_time`).
use romevi_guard_api::facts::effect;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use crate::app::Hub;
use crate::world::buckets::MainSky;
use crate::world::entities::Refusal;
use crate::world::routing::{Held, HoldRefused, Lockdown, Outlook, Place, Sky, Step};

impl Hub {
    /// The server's own sky now, its clock and weather: bucket 0's while it follows them.
    pub(crate) fn zero_sky(&self) -> Sky {
        let wall = crate::app::hub::wall_clock();
        self.world_store
            .get()
            .map_or(Sky::NOON, |store| store.sky(wall))
    }

    /// Bucket 0's sky and the time: what a bucket's rule is given.
    pub(super) fn sky_now(&self) -> (Sky, Instant) {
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
        let moved = self
            .decide(|world| world.set_player_bucket(player, bucket, sky).ok_or(()))
            .is_ok();
        if moved {
            self.observe_effects(player, effect::MOVES | effect::VISIBLE, None);
        }
        moved
    }

    /// `player:SetSkyHold`: `resource`'s hold of `player`'s sky, or none to let go of it. Their
    /// game is sent its world again when what it shows changed.
    pub(crate) fn set_sky_hold(
        &self,
        player: PlayerId,
        resource: &str,
        held: Option<Held>,
    ) -> Result<(), HoldRefused> {
        self.decide(|world| world.set_sky_hold(player, resource, held))
    }

    /// `player:GetSkyHold`: `resource`'s own hold of `player`'s sky.
    pub(crate) fn sky_hold(&self, player: PlayerId, resource: &str) -> Option<Held> {
        self.world(|world| world.sky_hold(player, resource))
    }

    /// The bucket entity `id` is in.
    pub(crate) fn entity_bucket(&self, id: EntityId) -> Option<u32> {
        self.with_entity(id, |entity| entity.bucket)
    }

    /// `SetEntityRoutingBucket` for a vehicle, ped or object.
    pub(crate) fn set_entity_bucket(&self, id: EntityId, bucket: u32) -> Result<(), Refusal> {
        let sky = self.sky_now();
        self.decide(|world| world.set_entity_bucket(id, bucket, sky))?;
        self.observe_entity(id, effect::MOVES, None);
        Ok(())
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

    /// `SetRoutingBucketTime`: seconds after midnight. Refused for bucket 0 while it is the
    /// server's.
    pub(crate) fn set_bucket_time(&self, bucket: u32, seconds: u32) -> Result<(), &'static str> {
        let (main, sky) = (self.main_sky(), self.sky_now());
        self.decide(|world| world.set_bucket_time(bucket, seconds, main, sky))
    }

    /// `FreezeRoutingBucketTime`. Refused for bucket 0 while it is the server's.
    pub(crate) fn freeze_bucket_time(&self, bucket: u32, frozen: bool) -> Result<(), &'static str> {
        let (main, sky) = (self.main_sky(), self.sky_now());
        self.decide(|world| world.freeze_bucket_time(bucket, frozen, main, sky))
    }

    /// How many times faster than real time `bucket`'s clock runs. Refused for bucket 0 while
    /// it is the server's.
    pub(crate) fn set_bucket_speed(&self, bucket: u32, speed: f32) -> Result<(), &'static str> {
        let (main, sky) = (self.main_sky(), self.sky_now());
        self.decide(|world| world.set_bucket_speed(bucket, speed, main, sky))
    }

    /// `SetRoutingBucketWeather`, changing over `over` (`weather_change_seconds` when none).
    /// Refused for bucket 0 while it is the server's.
    pub(crate) fn set_bucket_weather(
        &self,
        bucket: u32,
        weather: u32,
        over: Option<Duration>,
    ) -> Result<(), &'static str> {
        let over = over.unwrap_or_else(|| self.weather_change());
        let (main, sky) = (self.main_sky(), self.sky_now());
        self.decide(|world| world.set_bucket_weather(bucket, (weather, over), main, sky))
    }

    /// `bucket:SetWeatherPlan`: each step changes in over `weather_change_seconds`. Refused for
    /// bucket 0 while it is the server's, and outside a plan's limits.
    pub(crate) fn set_bucket_weather_plan(
        &self,
        bucket: u32,
        steps: Vec<Step>,
    ) -> Result<(), &'static str> {
        let over = self.weather_change();
        let (main, sky) = (self.main_sky(), self.sky_now());
        self.decide(|world| world.set_bucket_weather_plan(bucket, (steps, over), main, sky))
    }

    /// What comes in `bucket`'s weather for `ahead` game hours (none: as far as its plan goes).
    pub(crate) fn bucket_forecast(&self, bucket: u32, ahead: Option<f64>) -> Vec<Outlook> {
        let (zero, now) = self.sky_now();
        self.world(|world| world.entities.routing.forecast(bucket, ahead, zero, now))
    }

    /// Change the weather of the buckets whose plan has a step due at `now`
    /// (`weather_change_seconds` for each change). Every resource tick.
    pub(crate) fn run_weather_plans(&self, now: Instant) {
        let (over, zero) = (self.weather_change(), self.zero_sky());
        let decisions = self.world(|world| world.run_weather_plans(over, (zero, now)));
        self.dispatch(decisions);
    }

    /// Bucket 0 back to the server's clock and weather when the owner has
    /// `resources_set_weather_time` off; its games are sent them at once. Every resource tick.
    pub(crate) fn follow_main_sky(&self) {
        if self.main_sky() == MainSky::Servers {
            let decisions = self.world(|world| world.release_main_sky());
            self.dispatch(decisions);
        }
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

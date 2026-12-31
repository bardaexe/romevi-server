// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets (`crate::world::buckets` and `crate::world::routing` hold the rules): a
//! player or an entity moved, a bucket's settings changed, a bucket closed. Bucket 0's sky
//! (`zero`) is the server's clock and weather, which the server reads for each call; bucket 0
//! has a sky of its own only when the owner lets resources set it ([`MainSky`]).
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use romevi_session::shared_world::valid_speed;
use serde_json::json;

use crate::world::World;
use crate::world::buckets::{self, MAIN_IS_SERVERS, MainSky};
use crate::world::carries::Ended;
use crate::world::decisions::Decisions;
use crate::world::entities::{Happening, Refusal, Removal};
use crate::world::features::rules::Scope;
use crate::world::routing::{Lockdown, Place, Plan, Routing, Sky, Step};
use crate::world::rules::told;
use crate::world::vehicles::seat_order;

/// Why a clock's speed is refused: one that is not above 0 and at most
/// [`romevi_session::shared_world::MAX_CLOCK_SPEED`].
const BAD_SPEED: &str = "a clock's speed is above 0 and at most 1440";

/// What tells a bucket's order `world` apart from the one sent before: the bucket and its
/// revision.
pub(crate) type Stamp = (u32, u64);

impl<L> World<L> {
    /// What `player`'s game is sent of their bucket (with the sky a resource holds for them),
    /// and what tells it apart from before. A change of a hold sends their world itself
    /// (`World::set_sky_hold`).
    pub(crate) fn place_of(&self, player: PlayerId, (zero, now): (Sky, Instant)) -> (Place, Stamp) {
        let routing = &self.entities.routing;
        let bucket = routing.bucket_of(player);
        (
            routing.place_for(player, zero, now),
            (bucket, routing.revision(bucket)),
        )
    }

    /// The bucket `player` is in; none when no such player is here.
    pub(crate) fn player_bucket(&self, player: PlayerId) -> Option<u32> {
        self.players
            .contains_key(&player)
            .then(|| self.entities.routing.bucket_of(player))
    }

    /// `SetPlayerRoutingBucket`: none when no such player is here. A player who moved has their
    /// game sent their new bucket's world.
    pub(crate) fn set_player_bucket(
        &mut self,
        player: PlayerId,
        bucket: u32,
        moment: (Sky, Instant),
    ) -> Option<Decisions> {
        if !self.players.contains_key(&player) {
            return None;
        }
        let mut decisions = Decisions::default();
        if self.move_player(player, bucket, moment, &mut decisions) {
            decisions.worlds.push(player);
        }
        Some(decisions)
    }

    /// Move `player` to `bucket`: out of their seat, what their game simulates handed over,
    /// their burn ended. Whether they were in another bucket.
    fn move_player(
        &mut self,
        player: PlayerId,
        bucket: u32,
        (zero, now): (Sky, Instant),
        decisions: &mut Decisions,
    ) -> bool {
        let from = self.entities.routing.bucket_of(player);
        if from == bucket {
            return false;
        }
        let mut happenings = Vec::new();
        if let Some((entity, seat)) = self.entities.leave(player) {
            decisions.order([player], &seat_order(entity, None));
            happenings.push(Happening::Left {
                player,
                entity,
                seat,
            });
        }
        for id in self.entities.simulated_by(player) {
            let ambient = self.entities.get(id).is_some_and(|e| e.ambient());
            if let Some(handover) = self.entities.hand(id, None)
                && !ambient
            {
                happenings.push(handover);
            }
        }
        self.entities.routing.put(player, bucket, zero, now);
        self.whereabouts_changed();
        self.blasts.moved(player);
        self.end_carry(player, Ended::Bucket, decisions);
        told(happenings, decisions);
        debug!(
            "player",
            "{} is in routing bucket {bucket} now (was {from}) · #{}",
            self.name(player),
            player.get()
        );
        true
    }

    /// `SetEntityRoutingBucket` for a vehicle, ped or object: whoever sits in it gets out (a
    /// player's game is ordered to), a ped leaves its seat, and a game of the new bucket takes
    /// it up.
    pub(crate) fn set_entity_bucket(
        &mut self,
        id: EntityId,
        bucket: u32,
        (zero, now): (Sky, Instant),
    ) -> Result<Decisions, Refusal> {
        let mut decisions = Decisions::default();
        if self.entities.get(id).is_none() {
            return Err(Refusal::Unknown);
        }
        self.entities.routing.open(bucket, zero, now);
        let happenings = self.entities.move_entity(id, bucket)?;
        for happening in &happenings {
            if let Happening::Left { player, entity, .. } = happening
                && !crate::world::entities::is_ped(*player)
            {
                decisions.order([*player], &seat_order(*entity, None));
            }
        }
        told(happenings, &mut decisions);
        Ok(decisions)
    }

    /// The players in `bucket`, by id.
    pub(crate) fn players_in_bucket(&self, bucket: u32) -> Vec<PlayerId> {
        self.players
            .keys()
            .copied()
            .filter(|id| self.entities.routing.bucket_of(*id) == bucket)
            .collect()
    }

    /// A change to `bucket`'s settings, `changed` or not: its games are sent its world again.
    fn bucket_changed(&self, bucket: u32, changed: bool) -> Decisions {
        let mut decisions = Decisions::default();
        if changed {
            decisions.worlds = self.players_in_bucket(bucket);
        }
        decisions
    }

    /// `SetRoutingBucketPopulationEnabled`. Off, the bucket's street entities leave the world
    /// now.
    pub(crate) fn set_bucket_population(
        &mut self,
        bucket: u32,
        on: bool,
        (zero, now): (Sky, Instant),
    ) -> Decisions {
        let changed = self.entities.routing.set_population(bucket, on, zero, now);
        let mut happenings = Vec::new();
        if changed && !on {
            let streets: Vec<EntityId> = self
                .entities
                .all()
                .filter(|e| e.bucket == bucket && e.ambient())
                .map(|e| e.id)
                .collect();
            for id in streets {
                happenings.extend(self.entities.take_out(id, Removal::Unseen));
            }
        }
        let mut decisions = self.bucket_changed(bucket, changed);
        told(happenings, &mut decisions);
        decisions
    }

    /// `SetRoutingBucketEntityLockdownMode`.
    pub(crate) fn set_bucket_lockdown(
        &mut self,
        bucket: u32,
        mode: Lockdown,
        (zero, now): (Sky, Instant),
    ) {
        self.entities.routing.set_lockdown(bucket, mode, zero, now);
        debug!(
            "resource",
            "routing bucket {bucket}'s entity lockdown is {} now",
            mode.name()
        );
    }

    /// A change to `bucket`'s sky by `change`, when `main` lets a resource make it: refused for
    /// bucket 0 while it is the server's.
    fn sky_changed(
        &mut self,
        bucket: u32,
        main: MainSky,
        change: impl FnOnce(&mut Routing) -> bool,
    ) -> Result<Decisions, &'static str> {
        if !main.allows(bucket) {
            return Err(MAIN_IS_SERVERS);
        }
        let changed = change(&mut self.entities.routing);
        Ok(self.bucket_changed(bucket, changed))
    }

    /// `SetRoutingBucketTime`: seconds after midnight.
    pub(crate) fn set_bucket_time(
        &mut self,
        bucket: u32,
        seconds: u32,
        main: MainSky,
        (zero, now): (Sky, Instant),
    ) -> Result<Decisions, &'static str> {
        self.sky_changed(bucket, main, |routing| {
            routing.set_time(bucket, seconds, zero, now)
        })
    }

    /// `FreezeRoutingBucketTime`.
    pub(crate) fn freeze_bucket_time(
        &mut self,
        bucket: u32,
        frozen: bool,
        main: MainSky,
        (zero, now): (Sky, Instant),
    ) -> Result<Decisions, &'static str> {
        self.sky_changed(bucket, main, |routing| {
            routing.freeze(bucket, frozen, zero, now)
        })
    }

    /// How many times faster than real time `bucket`'s clock runs: above 0, at most
    /// [`romevi_session::shared_world::MAX_CLOCK_SPEED`].
    pub(crate) fn set_bucket_speed(
        &mut self,
        bucket: u32,
        speed: f32,
        main: MainSky,
        (zero, now): (Sky, Instant),
    ) -> Result<Decisions, &'static str> {
        if !valid_speed(speed) {
            return Err(BAD_SPEED);
        }
        self.sky_changed(bucket, main, |routing| {
            routing.set_speed(bucket, speed, zero, now)
        })
    }

    /// `SetRoutingBucketWeather`: `weather`, changing to it over a while (at once for zero).
    pub(crate) fn set_bucket_weather(
        &mut self,
        bucket: u32,
        weather: (u32, Duration),
        main: MainSky,
        (zero, now): (Sky, Instant),
    ) -> Result<Decisions, &'static str> {
        self.sky_changed(bucket, main, |routing| {
            routing.set_weather(bucket, weather, zero, now)
        })
    }

    /// `bucket:SetWeatherPlan`: `steps` one after another on the bucket's clock, each coming in
    /// over `over`; no steps end its plan. Refused outside a plan's limits.
    pub(crate) fn set_bucket_weather_plan(
        &mut self,
        bucket: u32,
        (steps, over): (Vec<Step>, Duration),
        main: MainSky,
        (zero, now): (Sky, Instant),
    ) -> Result<Decisions, &'static str> {
        if !main.allows(bucket) {
            return Err(MAIN_IS_SERVERS);
        }
        let plan = Plan::new(steps, now)?;
        self.sky_changed(bucket, main, |routing| {
            routing.set_weather_plan(bucket, (plan, over), zero, now)
        })
    }

    /// The steps of the buckets' weather plans that fell due at `now`, each coming in over
    /// `over`: their games are sent their bucket's world again.
    pub(crate) fn run_weather_plans(
        &mut self,
        over: Duration,
        (zero, now): (Sky, Instant),
    ) -> Decisions {
        let mut decisions = Decisions::default();
        for bucket in self.entities.routing.run_plans(over, zero, now) {
            decisions.worlds.extend(self.players_in_bucket(bucket));
        }
        decisions
    }

    /// Bucket 0 follows the server's clock and weather again (the owner turned
    /// `resources_set_weather_time` off): its games are sent them at once, when it had its own.
    pub(crate) fn release_main_sky(&mut self) -> Decisions {
        let changed = self.entities.routing.release_main();
        if changed {
            info!(
                "resource",
                "bucket 0's weather and time are the server's again (resources_set_weather_time is off)"
            );
        }
        self.bucket_changed(0, changed)
    }

    /// `DeleteRoutingBucket`: whether it was open. Refused for bucket 0.
    pub(crate) fn delete_bucket(
        &mut self,
        bucket: u32,
        moment: (Sky, Instant),
    ) -> Result<(bool, Decisions), &'static str> {
        if bucket == 0 {
            return Err("bucket 0 is the default world: it cannot be deleted");
        }
        let mut decisions = Decisions::default();
        let open = self.entities.routing.is_open(bucket);
        let moved = self.close_bucket(bucket, moment, &mut decisions);
        if open {
            info!("resource", "routing bucket {bucket} was deleted");
        }
        decisions.worlds.extend(moved);
        Ok((open, decisions))
    }

    /// Close the buckets no player has been in for `after` (none: never), at `now`.
    pub(crate) fn close_idle_buckets(
        &mut self,
        after: Option<Duration>,
        (zero, now): (Sky, Instant),
    ) -> Decisions {
        let mut decisions = Decisions::default();
        let mut moved = Vec::new();
        for bucket in self.entities.routing.idle(now, after) {
            info!(
                "resource",
                "routing bucket {bucket} closed: no player was in it for {} s",
                after.map_or(0, |after| after.as_secs())
            );
            moved.extend(self.close_bucket(bucket, (zero, now), &mut decisions));
        }
        decisions.worlds.extend(moved);
        decisions
    }

    /// Close `bucket`: its players to bucket 0, its entities out of the world, its settings
    /// and game-system rules forgotten, and resources told (`routingBucketClosed`) when it was open. The players
    /// moved.
    pub(crate) fn close_bucket(
        &mut self,
        bucket: u32,
        moment: (Sky, Instant),
        decisions: &mut Decisions,
    ) -> Vec<PlayerId> {
        let members = self.players_in_bucket(bucket);
        for player in &members {
            self.move_player(*player, 0, moment, decisions);
        }
        let inside: Vec<EntityId> = self
            .entities
            .all()
            .filter(|e| e.bucket == bucket)
            .map(|e| e.id)
            .collect();
        let mut happenings = Vec::new();
        for id in inside {
            happenings.extend(self.entities.take_out(id, Removal::BucketClosed));
        }
        told(happenings, decisions);
        self.system_rules.forget(Scope::Bucket(bucket));
        if self.entities.routing.close(bucket)
            && let Ok(event) = Event::new(buckets::CLOSED, vec![json!(bucket)])
        {
            decisions.resources.push((0, event));
        }
        members
    }
}

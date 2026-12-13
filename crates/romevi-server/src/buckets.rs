//! Routing buckets: worlds side by side on one server, as FiveM's routing buckets.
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
//!   are told the streets are shared and given no cells (so each deletes its own population), and
//!   their densities are 0; the bucket's street entities leave the world at once.
//! - **Lockdown** (FiveM's entity lockdown): what the games in a bucket may bring into the world.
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

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::resource::Event;
use serde_json::json;

use crate::entities::{Happening, Refusal, Removal};
use crate::referee::Decisions;
use crate::{Lobby, Shared};

/// How long a bucket nobody is in stays open, unless the owner sets
/// `routing_bucket_idle_seconds`.
pub(crate) const DEFAULT_IDLE: Duration = Duration::from_secs(300);
/// The server's clock runs this many times faster than real time (`world`).
const CLOCK_RATE: u64 = 30;
/// Seconds in a day.
const DAY: u64 = 86_400;
/// The time of day of a server without a world database: noon.
const NOON: u32 = 43_200;

/// What the games in a bucket may bring into the world (FiveM's entity lockdown modes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Lockdown {
    /// Anything: vehicles of their own and their streets' population.
    #[default]
    Inactive,
    /// Their streets' population, no vehicle of their own.
    Relaxed,
    /// Nothing.
    Strict,
}

impl Lockdown {
    pub(crate) fn parse(mode: &str) -> Option<Self> {
        match mode.trim().to_ascii_lowercase().as_str() {
            "inactive" => Some(Self::Inactive),
            "relaxed" => Some(Self::Relaxed),
            "strict" => Some(Self::Strict),
            _ => None,
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Relaxed => "relaxed",
            Self::Strict => "strict",
        }
    }

    /// Whether a game may bring a vehicle of its own in (`vehicle.propose`).
    pub(crate) fn vehicles(self) -> bool {
        self == Self::Inactive
    }

    /// Whether a game may share its streets' population (`street.propose`).
    pub(crate) fn streets(self) -> bool {
        self != Self::Strict
    }
}

/// A bucket's time of day (seconds after midnight) and weather (the game's key; 0 the game's
/// own), and whether its clock stands still.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sky {
    pub seconds: u32,
    pub weather: u32,
    pub frozen: bool,
}

impl Sky {
    /// A server without a world database: noon, the game's own weather.
    pub(crate) const NOON: Self = Self {
        seconds: NOON,
        weather: 0,
        frozen: false,
    };
}

/// What a game is sent of its bucket in `romevi:world`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub bucket: u32,
    pub sky: Sky,
    pub population: bool,
}

/// A bucket's own clock: a reading, when it was taken, and whether it runs.
#[derive(Clone, Copy, Debug)]
struct Clock {
    seconds: u32,
    since: Instant,
    frozen: bool,
}

impl Clock {
    fn at(&self, now: Instant) -> u32 {
        if self.frozen {
            return self.seconds;
        }
        let elapsed = now.saturating_duration_since(self.since).as_millis() as u64;
        ((u64::from(self.seconds) + elapsed * CLOCK_RATE / 1000) % DAY) as u32
    }
}

/// One open bucket's settings.
#[derive(Clone, Debug)]
pub(crate) struct Bucket {
    pub population: bool,
    pub lockdown: Lockdown,
    /// Its own clock and weather; none for bucket 0, which follows the server's.
    sky: Option<(Clock, u32)>,
    /// Since when no player is in it, as [`Routing::idle`] last saw.
    empty_since: Option<Instant>,
    /// Changes with each of its settings, and is never the same in two buckets: what a game was
    /// sent is told apart from what it should have.
    revision: u64,
}

/// Which bucket each player is in, and the open buckets' settings. Kept with the entities
/// (`entities::Registry::routing`), whose rules it is part of.
#[derive(Debug)]
pub(crate) struct Routing {
    /// The players outside bucket 0.
    players: BTreeMap<PlayerId, u32>,
    /// The open buckets, bucket 0 always.
    buckets: BTreeMap<u32, Bucket>,
    revisions: u64,
}

impl Default for Routing {
    fn default() -> Self {
        Self {
            players: BTreeMap::new(),
            buckets: BTreeMap::from([(
                0,
                Bucket {
                    population: true,
                    lockdown: Lockdown::Inactive,
                    sky: None,
                    empty_since: None,
                    revision: 0,
                },
            )]),
            revisions: 0,
        }
    }
}

impl Routing {
    /// The bucket `player` is in.
    pub(crate) fn bucket_of(&self, player: PlayerId) -> u32 {
        self.players.get(&player).copied().unwrap_or(0)
    }

    /// Open `bucket` if it is not: it starts with `zero`, bucket 0's sky now, its clock running.
    pub(crate) fn open(&mut self, bucket: u32, zero: Sky, now: Instant) -> &mut Bucket {
        let fresh = self.revisions + 1;
        let opened = self.buckets.entry(bucket).or_insert_with(|| Bucket {
            population: true,
            lockdown: Lockdown::Inactive,
            sky: Some((
                Clock {
                    seconds: zero.seconds,
                    since: now,
                    frozen: false,
                },
                zero.weather,
            )),
            empty_since: Some(now),
            revision: fresh,
        });
        if opened.revision == fresh {
            self.revisions = fresh;
        }
        opened
    }

    /// Put `player` in `bucket` (opened if it is not): the bucket they were in.
    pub(crate) fn put(&mut self, player: PlayerId, bucket: u32, zero: Sky, now: Instant) -> u32 {
        self.open(bucket, zero, now);
        let before = if bucket == 0 {
            self.players.remove(&player)
        } else {
            self.players.insert(player, bucket)
        };
        before.unwrap_or(0)
    }

    /// `player` left the server.
    pub(crate) fn forget(&mut self, player: PlayerId) {
        self.players.remove(&player);
    }

    pub(crate) fn is_open(&self, bucket: u32) -> bool {
        self.buckets.contains_key(&bucket)
    }

    /// The open buckets, in order: 0 first.
    pub(crate) fn open_buckets(&self) -> Vec<u32> {
        self.buckets.keys().copied().collect()
    }

    /// Whether `bucket` has a population (a bucket not open would).
    pub(crate) fn populated(&self, bucket: u32) -> bool {
        self.buckets.get(&bucket).is_none_or(|b| b.population)
    }

    pub(crate) fn lockdown(&self, bucket: u32) -> Lockdown {
        self.buckets
            .get(&bucket)
            .map_or(Lockdown::Inactive, |b| b.lockdown)
    }

    /// What tells `bucket`'s settings apart from what they were.
    pub(crate) fn revision(&self, bucket: u32) -> u64 {
        self.buckets.get(&bucket).map_or(0, |b| b.revision)
    }

    /// Change `bucket` (opened if it is not) with `edit`; a new revision when it changed
    /// something (`edit`'s answer).
    fn change(
        &mut self,
        bucket: u32,
        zero: Sky,
        now: Instant,
        edit: impl FnOnce(&mut Bucket) -> bool,
    ) -> bool {
        let fresh = self.revisions + 1;
        let opened = self.open(bucket, zero, now);
        let changed = edit(opened);
        if changed {
            let revision = fresh.max(opened.revision + 1);
            opened.revision = revision;
            self.revisions = self.revisions.max(revision);
        }
        changed
    }

    /// Population on or off in `bucket`: whether it changed.
    pub(crate) fn set_population(
        &mut self,
        bucket: u32,
        on: bool,
        zero: Sky,
        now: Instant,
    ) -> bool {
        self.change(bucket, zero, now, |b| {
            std::mem::replace(&mut b.population, on) != on
        })
    }

    pub(crate) fn set_lockdown(&mut self, bucket: u32, mode: Lockdown, zero: Sky, now: Instant) {
        self.change(bucket, zero, now, |b| {
            std::mem::replace(&mut b.lockdown, mode) != mode
        });
    }

    /// Set `bucket`'s time of day (seconds after midnight); a frozen clock stays frozen there.
    /// False for bucket 0, which follows the server's.
    pub(crate) fn set_time(&mut self, bucket: u32, seconds: u32, zero: Sky, now: Instant) -> bool {
        bucket != 0
            && self.change(bucket, zero, now, |b| {
                if let Some((clock, _)) = &mut b.sky {
                    *clock = Clock {
                        seconds: seconds % DAY as u32,
                        since: now,
                        frozen: clock.frozen,
                    };
                }
                true
            })
    }

    /// Stop or start `bucket`'s clock where it is now. False for bucket 0.
    pub(crate) fn freeze(&mut self, bucket: u32, frozen: bool, zero: Sky, now: Instant) -> bool {
        bucket != 0
            && self.change(bucket, zero, now, |b| {
                if let Some((clock, _)) = &mut b.sky {
                    *clock = Clock {
                        seconds: clock.at(now),
                        since: now,
                        frozen,
                    };
                }
                true
            })
    }

    /// Set `bucket`'s weather. False for bucket 0.
    pub(crate) fn set_weather(
        &mut self,
        bucket: u32,
        weather: u32,
        zero: Sky,
        now: Instant,
    ) -> bool {
        bucket != 0
            && self.change(bucket, zero, now, |b| {
                if let Some((_, own)) = &mut b.sky {
                    *own = weather;
                }
                true
            })
    }

    /// `bucket`'s sky now: bucket 0's (`zero`) for bucket 0, and for a bucket not open, which
    /// would start with it.
    pub(crate) fn sky(&self, bucket: u32, zero: Sky, now: Instant) -> Sky {
        match self.buckets.get(&bucket).and_then(|b| b.sky) {
            Some((clock, weather)) => Sky {
                seconds: clock.at(now),
                weather,
                frozen: clock.frozen,
            },
            None => zero,
        }
    }

    /// What a game in `bucket` is sent of it.
    pub(crate) fn place(&self, bucket: u32, zero: Sky, now: Instant) -> Place {
        Place {
            bucket,
            sky: self.sky(bucket, zero, now),
            population: self.populated(bucket),
        }
    }

    /// Forget `bucket` (never 0): whether it was open. Its players, if any are left, are in
    /// bucket 0 again.
    pub(crate) fn close(&mut self, bucket: u32) -> bool {
        if bucket == 0 {
            return false;
        }
        self.players.retain(|_, b| *b != bucket);
        self.buckets.remove(&bucket).is_some()
    }

    /// The buckets (never 0) no player has been in for `after` at `now`: to close. None: no
    /// bucket closes on its own.
    pub(crate) fn idle(&mut self, now: Instant, after: Option<Duration>) -> Vec<u32> {
        let occupied: BTreeSet<u32> = self.players.values().copied().collect();
        let mut due = Vec::new();
        for (number, bucket) in self.buckets.iter_mut().filter(|(n, _)| **n != 0) {
            if occupied.contains(number) {
                bucket.empty_since = None;
                continue;
            }
            let since = *bucket.empty_since.get_or_insert(now);
            if after.is_some_and(|after| now.saturating_duration_since(since) >= after) {
                due.push(*number);
            }
        }
        due
    }
}

/// A bucket's number as a script gives it: 0 to 4294967295.
pub(crate) fn number(value: i64) -> Option<u32> {
    u32::try_from(value).ok()
}

impl Shared {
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
                    let _ = stream.send(crate::resources::Outgoing::World);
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
            if let Some(order) = crate::driving::seat_order(entity, None) {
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
        crate::driving::told(happenings, decisions);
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
                    && !crate::entities::is_ped(*player)
                    && let Some(order) = crate::driving::seat_order(*entity, None)
                {
                    decisions.order([*player], &order);
                }
            }
            crate::driving::told(happenings, &mut decisions);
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
            crate::driving::told(happenings, &mut decisions);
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
        crate::driving::told(happenings, decisions);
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

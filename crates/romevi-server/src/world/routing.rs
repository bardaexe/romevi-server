// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which routing bucket each player is in, and the open buckets' settings: population,
//! lockdown, time and weather (`crate::world::buckets` is the service around it).
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::shared_world::{Blend, DEFAULT_CLOCK_SPEED};

mod clock;
mod holds;
mod plan;
mod weather;
use clock::{Clock, DAY};
pub(crate) use holds::{Held, HoldRefused, SkyHolds};
#[cfg(test)]
pub(crate) use plan::MAX_PLAN_STEPS;
pub(crate) use plan::{Outlook, Plan, Step};
use weather::Weather;

/// The time of day of a server without a world database: noon.
const NOON: u32 = 43_200;

/// What the games in a bucket may bring into the world (the entity lockdown modes).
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
/// own), whether its clock stands still, the change of weather under way, and how many times
/// faster than real time its clock runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sky {
    pub seconds: u32,
    pub weather: u32,
    pub frozen: bool,
    pub blend: Option<Blend>,
    pub speed: f32,
}

impl Sky {
    /// A server without a world database: noon, the game's own weather.
    pub(crate) const NOON: Self = Self {
        seconds: NOON,
        weather: 0,
        frozen: false,
        blend: None,
        speed: DEFAULT_CLOCK_SPEED,
    };

    /// A bucket's own clock and weather that start from this sky at `now`: its time, speed and
    /// frozen clock, and its weather held (a change under way is not copied).
    fn start(self, now: Instant) -> (Clock, Weather) {
        (
            Clock {
                seconds: self.seconds,
                since: now,
                frozen: self.frozen,
                speed: self.speed,
            },
            Weather::holding(self.weather),
        )
    }
}

/// What a game is sent of its bucket in the order `world`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub bucket: u32,
    pub sky: Sky,
    pub population: bool,
}

/// One open bucket's settings.
#[derive(Clone, Debug)]
pub(crate) struct Bucket {
    pub population: bool,
    pub lockdown: Lockdown,
    /// Its own clock and weather; none for bucket 0 while it follows the server's.
    sky: Option<(Clock, Weather)>,
    /// The weather plan under way on its own clock, if any.
    plan: Option<Plan>,
    /// Since when no player is in it, as [`Routing::idle`] last saw.
    empty_since: Option<Instant>,
    /// Changes with each of its settings, and is never the same in two buckets: what a game was
    /// sent is told apart from what it should have.
    revision: u64,
}

impl Bucket {
    /// Its own clock and weather, started from `zero` (bucket 0's sky, the server's) at `now` when
    /// it had none: only bucket 0 has none, until a resource sets its sky.
    fn own_sky(&mut self, zero: Sky, now: Instant) -> &mut (Clock, Weather) {
        self.sky.get_or_insert_with(|| zero.start(now))
    }

    /// Change its own clock with `edit` at `now`: its plan first banks what ran before.
    fn edit_clock(&mut self, zero: Sky, now: Instant, edit: impl FnOnce(&mut Clock)) {
        let (clock, _) = self.sky.get_or_insert_with(|| zero.start(now));
        if let Some(plan) = &mut self.plan {
            plan.read_again(clock, now);
        }
        edit(clock);
    }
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
    /// The skies resources hold for one player each, laid over their bucket's.
    holds: SkyHolds,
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
                    plan: None,
                    empty_since: None,
                    revision: 0,
                },
            )]),
            revisions: 0,
            holds: SkyHolds::default(),
        }
    }
}

impl Routing {
    /// The bucket `player` is in.
    pub(crate) fn bucket_of(&self, player: PlayerId) -> u32 {
        self.players.get(&player).copied().unwrap_or(0)
    }

    /// Open `bucket` if it is not: it starts with bucket 0's sky now (`zero` while bucket 0
    /// follows the server's), its time, weather, speed and frozen clock.
    pub(crate) fn open(&mut self, bucket: u32, zero: Sky, now: Instant) -> &mut Bucket {
        let fresh = self.revisions + 1;
        let main = self.sky(0, zero, now);
        let opened = self.buckets.entry(bucket).or_insert_with(|| Bucket {
            population: true,
            lockdown: Lockdown::Inactive,
            sky: Some(main.start(now)),
            plan: None,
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

    /// `player` left the server: their bucket and the skies held for them are forgotten.
    pub(crate) fn forget(&mut self, player: PlayerId) {
        self.players.remove(&player);
        self.holds.forget(player);
    }

    /// The skies resources hold for one player.
    pub(crate) fn holds(&self) -> &SkyHolds {
        &self.holds
    }

    pub(crate) fn holds_mut(&mut self) -> &mut SkyHolds {
        &mut self.holds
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

    // The setters of a bucket's sky. Bucket 0 follows the server's (`zero`) until one of them
    // gives it its own, started from the server's; whether a resource may is the rules' to say
    // (`crate::world::buckets::MainSky`).

    /// Set `bucket`'s time of day (seconds after midnight); a frozen clock stays frozen there.
    pub(crate) fn set_time(&mut self, bucket: u32, seconds: u32, zero: Sky, now: Instant) -> bool {
        self.change(bucket, zero, now, |b| {
            b.edit_clock(zero, now, |clock| {
                clock.seconds = seconds % DAY as u32;
                clock.since = now;
            });
            true
        })
    }

    /// Stop or start `bucket`'s clock where it is now.
    pub(crate) fn freeze(&mut self, bucket: u32, frozen: bool, zero: Sky, now: Instant) -> bool {
        self.change(bucket, zero, now, |b| {
            b.edit_clock(zero, now, |clock| {
                clock.read_again(now);
                clock.frozen = frozen;
            });
            true
        })
    }

    /// Run `bucket`'s clock `speed` times faster than real time from where it is now; a frozen
    /// clock stays frozen, and runs at it once started.
    pub(crate) fn set_speed(&mut self, bucket: u32, speed: f32, zero: Sky, now: Instant) -> bool {
        self.change(bucket, zero, now, |b| {
            b.edit_clock(zero, now, |clock| clock.set_speed(speed, now));
            true
        })
    }

    /// Set `bucket`'s weather, changing to it over `over` (at once for zero); its plan ends.
    pub(crate) fn set_weather(
        &mut self,
        bucket: u32,
        (weather, over): (u32, Duration),
        zero: Sky,
        now: Instant,
    ) -> bool {
        self.change(bucket, zero, now, |b| {
            b.plan = None;
            let (_, own) = b.own_sky(zero, now);
            own.change_to(weather, over, now);
            true
        })
    }

    /// Give `bucket` `plan`, its first weather coming in over `over`; none ends its plan and
    /// keeps the weather (no change, and no bucket opened, then).
    pub(crate) fn set_weather_plan(
        &mut self,
        bucket: u32,
        (plan, over): (Option<Plan>, Duration),
        zero: Sky,
        now: Instant,
    ) -> bool {
        let Some(plan) = plan else {
            if let Some(b) = self.buckets.get_mut(&bucket) {
                b.plan = None;
            }
            return false;
        };
        self.change(bucket, zero, now, |b| {
            let (_, own) = b.own_sky(zero, now);
            own.change_to(plan.first(), over, now);
            b.plan = Some(plan);
            true
        })
    }

    /// Change the weather of every bucket whose plan has a step due at `now`, over `over`; a
    /// plan whose steps are all over ends. The buckets whose weather changed, each with a new
    /// revision.
    pub(crate) fn run_plans(&mut self, over: Duration, zero: Sky, now: Instant) -> Vec<u32> {
        let planned: Vec<u32> = (self.buckets.iter())
            .filter(|(_, b)| b.plan.is_some())
            .map(|(number, _)| *number)
            .collect();
        let mut changed = Vec::new();
        for bucket in planned {
            if self.change(bucket, zero, now, |b| run_plan(b, over, now)) {
                changed.push(bucket);
            }
        }
        changed
    }

    /// What comes in `bucket`'s weather for `ahead` game hours (none: as far as its plan goes):
    /// its plan's forecast, or the weather it holds; nothing while the game chooses its own.
    pub(crate) fn forecast(
        &self,
        bucket: u32,
        ahead: Option<f64>,
        zero: Sky,
        now: Instant,
    ) -> Vec<Outlook> {
        let planned = self
            .buckets
            .get(&bucket)
            .and_then(|b| Some((b.plan.as_ref()?, b.sky?)));
        if let Some((plan, (clock, _))) = planned {
            return plan.forecast(&clock, now, ahead);
        }
        let weather = self.sky(bucket, zero, now).weather;
        (weather != 0)
            .then_some(Outlook {
                weather,
                starts_in: 0.0,
                hours: None,
            })
            .into_iter()
            .collect()
    }

    /// Bucket 0 follows the server's sky again: its own is forgotten, with a new revision.
    /// False when it had none.
    pub(crate) fn release_main(&mut self) -> bool {
        let Some(main) = self.buckets.get_mut(&0) else {
            return false;
        };
        main.plan = None;
        if main.sky.take().is_none() {
            return false;
        }
        let revision = (self.revisions + 1).max(main.revision + 1);
        main.revision = revision;
        self.revisions = revision;
        true
    }

    /// `bucket`'s sky now: its own, or bucket 0's (`zero`) for bucket 0 while it follows the
    /// server's and for a bucket not open, which would start with bucket 0's.
    pub(crate) fn sky(&self, bucket: u32, zero: Sky, now: Instant) -> Sky {
        match self.buckets.get(&bucket).and_then(|b| b.sky) {
            Some((clock, weather)) => Sky {
                seconds: clock.at(now),
                weather: weather.key,
                frozen: clock.frozen,
                blend: weather.blend(now),
                speed: clock.speed,
            },
            None if bucket == 0 => zero,
            None => self.sky(0, zero, now),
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

    /// What `player`'s game is sent: their bucket's, with the sky a resource holds for them laid
    /// over its own.
    pub(crate) fn place_for(&self, player: PlayerId, zero: Sky, now: Instant) -> Place {
        let mut place = self.place(self.bucket_of(player), zero, now);
        if let Some(held) = self.holds.top(player) {
            place.sky = held.over(place.sky);
        }
        place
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

/// Run `bucket`'s plan at `now`: its weather changes over `over` when a step fell due, and the
/// plan ends once its steps are over. Whether the weather changed.
fn run_plan(bucket: &mut Bucket, over: Duration, now: Instant) -> bool {
    let (Some(plan), Some((clock, weather))) = (&mut bucket.plan, &mut bucket.sky) else {
        return false;
    };
    let due = plan.due(clock, now);
    if plan.over(clock, now) {
        bucket.plan = None;
    }
    let Some(next) = due else {
        return false;
    };
    weather.change_to(next, over, now);
    true
}

#[cfg(test)]
mod tests;

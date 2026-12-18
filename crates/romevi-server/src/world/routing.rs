// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which routing bucket each player is in, and the open buckets' settings: population,
//! lockdown, time and weather (`crate::world::buckets` is the service around it).
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::shared_world::Blend;

mod weather;
use weather::Weather;

/// The server's clock runs this many times faster than real time (`world`).
const CLOCK_RATE: u64 = 30;
/// Seconds in a day.
const DAY: u64 = 86_400;
/// Milliseconds in a second.
const MILLIS_PER_SECOND: u64 = 1000;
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
/// own), whether its clock stands still, and the change of weather under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sky {
    pub seconds: u32,
    pub weather: u32,
    pub frozen: bool,
    pub blend: Option<Blend>,
}

impl Sky {
    /// A server without a world database: noon, the game's own weather.
    pub(crate) const NOON: Self = Self {
        seconds: NOON,
        weather: 0,
        frozen: false,
        blend: None,
    };
}

/// What a game is sent of its bucket in the order `world`.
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
        ((u64::from(self.seconds) + elapsed * CLOCK_RATE / MILLIS_PER_SECOND) % DAY) as u32
    }
}

/// One open bucket's settings.
#[derive(Clone, Debug)]
pub(crate) struct Bucket {
    pub population: bool,
    pub lockdown: Lockdown,
    /// Its own clock and weather; none for bucket 0, which follows the server's.
    sky: Option<(Clock, Weather)>,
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
                Weather::holding(zero.weather),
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

    /// Set `bucket`'s weather, changing to it over `over` (at once for zero). False for bucket 0.
    pub(crate) fn set_weather(
        &mut self,
        bucket: u32,
        (weather, over): (u32, Duration),
        zero: Sky,
        now: Instant,
    ) -> bool {
        bucket != 0
            && self.change(bucket, zero, now, |b| {
                if let Some((_, own)) = &mut b.sky {
                    own.change_to(weather, over, now);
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
                weather: weather.key,
                frozen: clock.frozen,
                blend: weather.blend(now),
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

#[cfg(test)]
mod tests;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets: worlds side by side on one server.
//!
//! - **Bucket 0** is the default world: every player starts there, and it never closes. Any
//!   other bucket (a `u32`) is open as soon as a player or an entity is put in it, or a resource
//!   sets one of its settings.
//! - **Everything is per bucket.** A player is sent only the players of their bucket (`views`)
//!   and hears only their voices (`net::voice`); a vehicle, ped or object is in one bucket, seen,
//!   simulated, sat in and taken only by players in it (`entities`, `props`); each bucket has its
//!   own street cells (`streets`); hits, explosions and fire reach only within a bucket
//!   (`referee`, `blasts`).
//! - **Time and weather.** Bucket 0 follows the server's (`world`: its clock, 30 times real
//!   time, and `world_weather`) unless the owner lets resources set it
//!   (`resources_set_weather_time`, [`MainSky`]): then the first change a resource makes gives
//!   bucket 0 a sky of its own, started from the server's, and turning the setting off gives it
//!   back to the server at once. Nothing a resource set is saved. Another bucket starts with
//!   bucket 0's of that moment (time, weather, its clock's speed and whether it stands still)
//!   and runs its own from then on, which a resource sets, freezes, speeds up or changes. Every
//!   game is sent its bucket's in the order `world`, which carries `bucket`, `frozen` and `speed`
//!   when they are not 0, false and 30. A bucket's weather changes at once, or over a while
//!   (`weather_change_seconds`, or the seconds a resource gives): the order then carries the
//!   change under way (`blend`), and the games show both weathers, the new one more and more.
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
//!   order `world` at once. Its views then drop the old bucket's players and entities and bring
//!   the new one's, as they do for anything out of range.
//!
//! The routing itself (which bucket each player and entity is in, each bucket's sky and
//! settings) is `world::routing`; the `World` methods that move players and close
//! buckets are `world::rules::buckets`, given bucket 0's sky by `app/buckets.rs`.
use std::time::Duration;

use crate::config::{MAX_SECONDS, Setting, Takes, Value, place};

/// The settings of buckets: how long an empty one stays open, how long a change of weather
/// takes when a resource gives no time, and whether resources may set bucket 0's sky.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "routing_bucket_idle_seconds",
        place("world", "routing_bucket_idle_seconds"),
        Takes::Whole(0, MAX_SECONDS, " seconds"),
        Value::Whole(DEFAULT_IDLE.as_secs()),
        module_path!(),
    ),
    Setting::live(
        "weather_change_seconds",
        place("world", "weather_change_seconds"),
        Takes::Whole(0, MAX_WEATHER_CHANGE_SECONDS, " seconds"),
        Value::Whole(0),
        module_path!(),
    ),
    Setting::live(
        RESOURCES_SET_WEATHER_TIME,
        place("world", "resources_set_weather_time"),
        Takes::Switch,
        Value::Switch(false),
        module_path!(),
    ),
];

/// The owner's switch that lets resources set bucket 0's weather and time; off, they are the
/// server's.
pub(crate) const RESOURCES_SET_WEATHER_TIME: &str = "resources_set_weather_time";

/// Who has bucket 0's (the main world's) weather and time, as the owner's
/// [`RESOURCES_SET_WEATHER_TIME`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MainSky {
    /// The server's clock and `world_weather`: resources set only other buckets'.
    Servers,
    /// Resources may set it as they set any bucket's.
    Resources,
}

impl MainSky {
    /// Whether a resource may set `bucket`'s weather and time.
    pub(crate) fn allows(self, bucket: u32) -> bool {
        bucket != 0 || self == Self::Resources
    }
}

/// The longest a change of weather takes, in seconds: what the order `world` allows.
pub(crate) const MAX_WEATHER_CHANGE_SECONDS: u64 =
    romevi_session::shared_world::MAX_BLEND_MS as u64 / 1000;

/// How long a bucket nobody is in stays open, unless the owner sets
/// `routing_bucket_idle_seconds`.
pub(crate) const DEFAULT_IDLE: Duration = Duration::from_secs(300);

/// To the resources: a routing bucket closed (`Bucket.OnClosed`), with its number.
pub(crate) const CLOSED: &str = "routingBucketClosed";

/// Why a time or weather is refused for bucket 0 while it is the server's.
pub(crate) const MAIN_IS_SERVERS: &str = "bucket 0's weather and time are the server's here: \
    resources_set_weather_time = true under [world] in server.toml lets resources set them";

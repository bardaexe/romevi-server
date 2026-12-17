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
//! - **Time and weather.** Bucket 0 follows the server's (`world`: its clock, and
//!   `world_weather`). Another bucket starts with bucket 0's of that moment and runs its own from
//!   then on, which a resource sets, freezes or changes. Every game is sent its bucket's in
//!   the order `world`, which carries `bucket` and `frozen` when they are not 0 and false.
//!   A bucket's weather changes at once, or over a while (`weather_change_seconds`, or the
//!   seconds a resource gives): the order then carries the change under way (`blend`), and the
//!   games show both weathers, the new one more and more.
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

use crate::config::{MAX_SECONDS, Setting, Takes, Value};

/// The settings of buckets: how long an empty one stays open, and how long a change of weather
/// takes when a resource gives no time.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "routing_bucket_idle_seconds",
        Takes::Whole(0, MAX_SECONDS, " seconds"),
        Value::Whole(DEFAULT_IDLE.as_secs()),
        module_path!(),
    ),
    Setting::live(
        "weather_change_seconds",
        Takes::Whole(0, MAX_WEATHER_CHANGE_SECONDS, " seconds"),
        Value::Whole(0),
        module_path!(),
    ),
];

/// The longest a change of weather takes, in seconds: what the order `world` allows.
pub(crate) const MAX_WEATHER_CHANGE_SECONDS: u64 =
    romevi_session::shared_world::MAX_BLEND_MS as u64 / 1000;

/// How long a bucket nobody is in stays open, unless the owner sets
/// `routing_bucket_idle_seconds`.
pub(crate) const DEFAULT_IDLE: Duration = Duration::from_secs(300);

/// To the resources: a routing bucket closed (`Bucket.OnClosed`), with its number.
pub(crate) const CLOSED: &str = "routingBucketClosed";

/// Why a time or weather is refused for bucket 0.
pub(crate) const ZERO_FOLLOWS: &str =
    "bucket 0 follows the server's time and weather (world_weather): set another bucket's";

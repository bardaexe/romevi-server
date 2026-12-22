// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events (muggings, accidents, encounters) on a server: what the owner
//! allows of them. One player's game is to run each event and the server to decide which, where
//! and how many; until that is built, no event starts and these settings are only kept.
//!
//! - [`SETTINGS`]: how many run at once, how far apart, how often, how much one may hold and pay.
//!   The kinds of event are game systems (`world::features`), so a resource can change them for
//!   one player or one routing bucket.
//! - [`Zones`]: where none may start.
mod zones;

pub(crate) use zones::{Added, Zones};

use crate::config::{Setting, Takes, Value};

/// Events that run at once in one routing bucket.
pub(crate) const DEFAULT_LIMIT: u64 = 8;
const MAX_LIMIT: u64 = 64;
/// Metres between two running events.
pub(crate) const DEFAULT_SPACING: u64 = 200;
const MIN_SPACING: u64 = 50;
const MAX_SPACING: u64 = 1000;
/// Seconds before the same player's game may run another.
pub(crate) const DEFAULT_COOLDOWN: u64 = 180;
const MAX_COOLDOWN: u64 = 3600;
/// Shared entities one event may hold.
pub(crate) const DEFAULT_ENTITIES: u64 = 24;
const MAX_EVENT_HOLDS: u64 = 64;
/// Cash one player may gain from one event: the largest amount the game's own events hold.
pub(crate) const DEFAULT_REWARD_LIMIT: u64 = 10_000;
/// The most a wallet holds.
const MAX_REWARD_LIMIT: u64 = i32::MAX as u64;

/// The owner's limits for the game's street events.
pub(crate) const SETTINGS: &[Setting] = &[
    limit("world_event_limit", (0, MAX_LIMIT), DEFAULT_LIMIT),
    limit(
        "world_event_spacing",
        (MIN_SPACING, MAX_SPACING),
        DEFAULT_SPACING,
    ),
    limit("world_event_cooldown", (0, MAX_COOLDOWN), DEFAULT_COOLDOWN),
    limit(
        "world_event_entities",
        (1, MAX_EVENT_HOLDS),
        DEFAULT_ENTITIES,
    ),
    limit(
        "world_event_reward_limit",
        (0, MAX_REWARD_LIMIT),
        DEFAULT_REWARD_LIMIT,
    ),
];

/// One of the limits: a whole number within `(from, to)`.
const fn limit(name: &'static str, (from, to): (u64, u64), default: u64) -> Setting {
    Setting::live(
        name,
        Takes::Whole(from, to, ""),
        Value::Whole(default),
        module_path!(),
    )
}

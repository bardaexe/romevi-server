// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The owner's limits for the street events: the table `[world_events]` of `server.toml`.

use crate::config::{Setting, Takes, Value, place};

/// Events that run at once in one routing bucket.
pub(crate) const DEFAULT_LIMIT: u64 = 8;
const MAX_LIMIT: u64 = romevi_session::order::MAX_HELD_EVENTS as u64;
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
    limit("world_event_limit", "limit", (0, MAX_LIMIT), DEFAULT_LIMIT),
    limit(
        "world_event_spacing",
        "spacing",
        (MIN_SPACING, MAX_SPACING),
        DEFAULT_SPACING,
    ),
    limit(
        "world_event_cooldown",
        "cooldown",
        (0, MAX_COOLDOWN),
        DEFAULT_COOLDOWN,
    ),
    limit(
        "world_event_entities",
        "entities",
        (1, MAX_EVENT_HOLDS),
        DEFAULT_ENTITIES,
    ),
    limit(
        "world_event_reward_limit",
        "reward_limit",
        (0, MAX_REWARD_LIMIT),
        DEFAULT_REWARD_LIMIT,
    ),
];

/// One of the limits, `key` under `[world_events]`: a whole number within `(from, to)`.
const fn limit(
    name: &'static str,
    key: &'static str,
    (from, to): (u64, u64),
    default: u64,
) -> Setting {
    Setting::live(
        name,
        place("world_events", key),
        Takes::Whole(from, to, ""),
        Value::Whole(default),
        module_path!(),
    )
}

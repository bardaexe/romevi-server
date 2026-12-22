// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events (muggings, accidents, encounters) on a server.
//!
//! **One player's game runs each event's script; the server owns the event.** The game's own
//! chooser says when and where. The server says who may host, checks each start and ends an event
//! when it must; it never plays one itself.
//!
//! - **Who may host** ([`hosts`]). A game whose build is known, whose player populates the street
//!   cell they stand in (so of players standing together exactly one), that hosts nothing now,
//!   whose [`Rules::cooldown`] is over, in a bucket under its limit and outside every free zone.
//!   Each game is told with the order `worldEvents`, when it changes, and with it the places
//!   already taken in its bucket and how much an event may share.
//! - **The start** ([`accept`]). The game asks its hook; the hook decides at once from what it was
//!   told and the game says so (`event.report`). The server checks the same again with its own state
//!   and answers with the order `eventAnswer`: the event's id, or a [`Refusal`]'s code. The
//!   resources are asked in between (`WorldEvent.OnStarting`); nothing of the event is shared
//!   before.
//! - **What it makes** ([`share`]). The host proposes the people, vehicles and things its script
//!   owns, a few at a time. Each is an entity like any other ([`Origin::Event`](crate::world::entities::Origin::Event)) that the host's
//!   game simulates for as long as the event runs, whoever is nearer: its script moves it. Only a
//!   player who takes the wheel of its car takes it from the event. One the host's game removes is
//!   gone for everyone.
//! - **Who takes part** ([`parts`]) and what it pays them ([`rewards`]): cash only, through the
//!   server, up to the owner's limit for each player and event.
//! - **The end** ([`ends`]). The host says its script is over, or the server ends the event
//!   ([`EndReason`]) and tells the host with the order `eventEnd`. Its people and vehicles join the
//!   streets where they stand, so nothing goes in front of a player; its things are removed.
//!
//! The settings are the owner's ([`SETTINGS`]); the kinds are game systems (`world::features`), so
//! a resource can change them for one player or one bucket. [`Zones`]: where none may start.
//! `world::rules::events` holds the `World` methods.
mod accept;
mod ends;
mod hosts;
mod parts;
mod programs;
mod rewards;
mod share;
mod table;
mod zones;

pub(crate) use accept::{Refusal, Start};
pub(crate) use ends::EndReason;
pub(crate) use hosts::{Asker, Kinds};
pub(crate) use parts::{How, attackers, beside};
pub(crate) use programs::{Kind, Program, by_name, every, program};
pub(crate) use rewards::Reward;
pub(crate) use share::{Shared, claim, of, release, seat, settle};
pub(crate) use zones::{Added, OWNER, Zones};

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::order::WorldEvents;

use crate::config::{Setting, Takes, Value};

/// How often the running events and who may host are looked at.
pub(crate) const LOOK_EVERY: Duration = Duration::from_secs(1);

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

/// The owner's rules for the events, as they are now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rules {
    /// `world_events`.
    pub(crate) on: bool,
    /// Events at once in one bucket.
    pub(crate) limit: usize,
    /// Metres between two.
    pub(crate) spacing: f32,
    /// How long after one a game may host the next.
    pub(crate) cooldown: Duration,
    /// Shared entities one may hold.
    pub(crate) entities: u16,
}

/// A running event.
#[derive(Clone, Debug)]
pub(crate) struct Running {
    /// The host game's own number for it.
    pub(crate) reference: u32,
    pub(crate) program: &'static Program,
    /// Which of the program's places.
    pub(crate) entry: u32,
    pub(crate) host: PlayerId,
    pub(crate) bucket: u32,
    pub(crate) started: Instant,
    /// Where its host stood when it started.
    pub(crate) at: [f32; 3],
    /// The resources let it start (`WorldEvent.OnStarting`): until then only its place is taken.
    pub(crate) accepted: bool,
    /// Who takes part, and by what.
    pub(crate) parts: BTreeMap<PlayerId, How>,
    /// What each gained from it, in dollars.
    paid: BTreeMap<PlayerId, i64>,
    /// Since when its host is far from there.
    far_since: Option<Instant>,
    /// Since when its host is not heard from.
    silent_since: Option<Instant>,
}

/// What the server keeps of one player's game as a host.
#[derive(Clone, Copy, Debug, Default)]
struct Host {
    /// Its build is known: it can run events.
    supported: bool,
    /// When its last event ended.
    rested: Option<Instant>,
}

/// The events of the world.
#[derive(Debug, Default)]
pub(crate) struct Events {
    running: BTreeMap<u32, Running>,
    /// The id the last event got; the first is 1.
    issued: u32,
    hosts: BTreeMap<PlayerId, Host>,
    /// What each game was told last.
    told: BTreeMap<PlayerId, WorldEvents>,
    looked: Option<Instant>,
    /// The events over lately, which may still pay.
    over: Vec<rewards::Over>,
    /// The events resources keep from starting, by program, and which resources do.
    refusers: BTreeMap<u32, BTreeSet<String>>,
    /// How many starts were refused, by reason, since the server started.
    refused: BTreeMap<Refusal, u64>,
}

impl Events {
    /// Whether the events are to be looked at again; marks them looked at.
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        let due = self
            .looked
            .is_none_or(|at| now.saturating_duration_since(at) >= LOOK_EVERY);
        if due {
            self.looked = Some(now);
        }
        due
    }

    /// The events that run, by id: not those the resources are still asked about.
    pub(crate) fn running(&self) -> impl Iterator<Item = (u32, &Running)> {
        self.running
            .iter()
            .filter(|(_, running)| running.accepted)
            .map(|(id, running)| (*id, running))
    }

    /// Event `id`, while it runs.
    pub(crate) fn get(&self, id: u32) -> Option<&Running> {
        self.running.get(&id).filter(|running| running.accepted)
    }

    /// The event `player`'s game hosts.
    pub(crate) fn hosted_by(&self, player: PlayerId) -> Option<(u32, &Running)> {
        self.running
            .iter()
            .find(|(_, running)| running.host == player)
            .map(|(id, running)| (*id, running))
    }

    /// The events that run in `bucket`.
    fn in_bucket(&self, bucket: u32) -> impl Iterator<Item = &Running> {
        self.running
            .values()
            .filter(move |running| running.bucket == bucket)
    }

    /// The starts refused so far, by reason.
    pub(crate) fn refusals(&self) -> impl Iterator<Item = (Refusal, u64)> {
        self.refused.iter().map(|(why, count)| (*why, *count))
    }

    /// How many games said their build is not known.
    pub(crate) fn unsupported(&self) -> usize {
        self.hosts.values().filter(|host| !host.supported).count()
    }
}

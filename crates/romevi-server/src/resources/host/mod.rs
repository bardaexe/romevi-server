// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource host: the script runtime, and everything the server keeps per player for the
//! resources. One file per job: starting and stopping (`lifecycle`), the players, their frames,
//! packets and push streams, the pages, the game's own interface, the scripts' outbound orders,
//! commands and presence.

use super::{
    catalog::{self, Bundle},
    entry,
};
use crate::identity::moderation;
use crate::resources::push_queue::PushSender;
mod assets;
mod commands;
mod flush;
mod frames;
mod gameui;
mod guard;
mod lifecycle;
mod looks;
mod marks;
mod models;
mod mods;
mod operators;
mod outbound;
mod packets;
mod pages;
mod particles;
mod phone;
mod photos;
mod players;
mod presence;
mod profiling;
mod recordings;
mod scope;
mod screens;
mod sight;
mod skies;
mod spawners;
pub(crate) use crate::world::decisions::Outgoing;
use romevi_script::{Outbound, Runtime, ScriptPlayer};
use romevi_session::Order;
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    time::Instant,
};

const NOT_PERMITTED: &str = "Command unavailable or not permitted.";
/// The most passes of one frame step: a chain of handlers that keeps answering itself goes on
/// in the next turn.
const MAX_PASSES: usize = 16;

/// The resource host: the runtime, and everything the server keeps per player for the
/// resources. Used on the resource service's thread only (and by tests).
pub(super) struct Host {
    /// The server; none in tests without one.
    world: Option<std::sync::Weak<crate::app::Hub>>,
    /// Spawns waiting for their games.
    entries: entry::Entries,
    /// What the world is asked to do, until [`Host::outgoing`] hands it over.
    actions: Vec<WorldAction>,
    /// The buffer [`Host::outgoing`] drains the runtime into, kept so a turn needs no new one.
    drained: Vec<Outbound>,
    pub runtime: Runtime,
    /// The resources started, in start order (dependencies first). One that stopped stays
    /// until it starts again or a refresh replaces the list.
    pub bundles: Vec<Bundle>,
    /// Per known player: the orders waiting for their game, oldest first.
    pub queues: BTreeMap<u64, VecDeque<Order>>,
    /// The players, as last handed over.
    players: BTreeMap<u64, ScriptPlayer>,
    /// The resources folder.
    root: PathBuf,
    /// The start list: as configured, then changed by the console's starts and stops.
    starts: Vec<String>,
    assets: catalog::Assets,
    /// The resources that did not load or start, and why.
    pub failed: Vec<(String, String)>,
    presence: BTreeMap<u64, serde_json::Value>,
    packets: BTreeMap<u64, (VecDeque<Vec<u8>>, usize)>,
    pushes: BTreeMap<u64, VecDeque<Instant>>,
    reports: BTreeMap<u64, VecDeque<Instant>>,
    published: Option<Vec<String>>,
    /// The asset files' hashes, kept between starts.
    hashes: crate::resources::assets::hash_cache::HashCache,
    /// The running resources with assets, by version, as last published.
    assets_published: Option<Vec<String>>,
    /// The streamed textures and the `replace` listings the world was last told of.
    textures_told: (std::collections::BTreeSet<String>, Vec<(String, String)>),
    /// Per player: the connection its push stream was opened on, and the stream.
    pub listeners: BTreeMap<u64, (u64, PushSender)>,
    in_world: std::collections::BTreeSet<u64>,
    /// Who joined and was not spawned yet, for the console.
    unspawned: spawners::Unspawned,
    /// Per game: the players whose looks it was told as they came into its view
    /// (`host::scope`).
    told: BTreeMap<u64, std::collections::BTreeSet<u64>>,
    pub(super) book: crate::resources::api::player::Players,
    /// The entities' shared data (`entity:SetData`).
    pub(super) entity_data: crate::resources::api::entity::data::Shared,
    pub(super) ui: super::gameui::Ui,
    ui_maintained: Option<Instant>,
    /// The blips and markers (`resources::marks`).
    pub(super) marks: super::marks::Shared,
    marks_maintained: Option<Instant>,
    /// The particle effects (`resources::particles`).
    pub(super) particles: super::particles::Shared,
    /// Who each player's game was shown, while a resource listens.
    sight: sight::Looks,
    /// What the server knows of models (`resources::models`).
    pub(super) models: super::models::Shared,
    /// The game's own phone for the resources.
    pub(super) phones: super::api::phone::Phones,
    /// Per player: the connection that holds their seat, as last seen.
    connections: BTreeMap<u64, u64>,
    /// Per player: the photos of their game the scripts wait on, oldest first (`photos`).
    photos: BTreeMap<u64, Vec<romevi_session::photo::Assembly>>,
    /// The recordings of players under way (`recordings`), shared with the capture streams.
    recordings: crate::resources::recordings::Shared,
    /// Per player: when their game's answers to spawns within the last second came.
    answers: BTreeMap<u64, VecDeque<Instant>>,
    /// The counts the resources' figures are worked out from (`resources::figures`).
    meter: super::figures::Meter,
    /// When the recording under way ends.
    profiling_until: Option<Instant>,
    /// What the resources printed, as `(resource, message)`.
    #[cfg(test)]
    pub(super) printed: Vec<(String, String)>,
}

/// What the host asks of the world (`resources::apply`).
pub(super) enum WorldAction {
    Moderate(moderation::Command),
    /// A game confirmed its spawn, on `connection` (0 when none was recorded).
    Enter {
        player: u64,
        connection: u64,
        prepared: entry::Prepared,
    },
    /// Hide the player until spawned again.
    Despawn(u64),
    /// Move the player there, turned the way given (radians) or as they face.
    Teleport(u64, [f32; 3], Option<f32>),
    /// A fight rule, and the resource that set it.
    Fight(String, romevi_script::FightRule),
    /// An explosion, projectile or fire rule or order, and the resource that gave it.
    Blast(String, romevi_script::Blast),
    /// Start the whole server again, and the resource that asked.
    RestartServer(String),
}

#[cfg(test)]
mod commands_tests;

#[cfg(test)]
mod frames_tests;

#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod movies_tests;

#[cfg(test)]
mod operators_tests;

#[cfg(test)]
mod outbound_tests;

#[cfg(test)]
mod players_tests;

#[cfg(test)]
mod presence_tests;

#[cfg(test)]
mod screens_tests;

#[cfg(test)]
mod sight_tests;

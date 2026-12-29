// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world's rules. [`World`] owns everything the players share: the roster and the world
//! side of each seat (`roster`), the entities and their routing buckets (`entities`, `routing`),
//! the fight rules, the blast book, the relationship groups and the models kept out of the
//! streets. Its methods (`rules`, `sync`) take what happened and the time, and return what they
//! decided (`decisions`); they never lock, send or read the clock. The world as its database
//! keeps it (`service`), the players' views (`views`), the motion checks (`motion`) and each
//! feature's own parts sit beside it.
pub(crate) mod allowance;
pub(crate) mod ammo;
pub(crate) mod blasts;
pub(crate) mod body_poses;
pub(crate) mod buckets;
pub(crate) mod budgets;
pub(crate) mod carries;
pub(crate) mod checks;
pub(crate) mod collisions;
pub(crate) mod decisions;
pub(crate) mod departures;
pub(crate) mod entities;
pub(crate) mod events;
pub(crate) mod fastenings;
pub(crate) mod features;
pub(crate) mod fights;
pub(crate) mod gameui;
pub(crate) mod looks;
pub(crate) mod marks;
pub(crate) mod models;
pub(crate) mod money;
pub(crate) mod motion;
pub(crate) mod objects;
pub(crate) mod pace;
pub(crate) mod particles;
pub(crate) mod peds;
pub(crate) mod phone;
pub(crate) mod radio;
pub(crate) mod recordings;
pub(crate) mod respawns;
pub(crate) mod roster;
pub(crate) mod routing;
pub(crate) mod rules;
pub(crate) mod screens;
pub(crate) mod service;
mod settings;
pub(crate) mod sight;
pub(crate) mod sits;
pub(crate) mod sky;
pub(crate) mod spectators;
pub(crate) mod streets;
pub(crate) mod sync;
pub(crate) mod textures;
pub(crate) mod vehicles;
pub(crate) mod views;
pub(crate) mod voice;
pub(crate) mod wishes;
pub(crate) use service::{Service, Settings};
#[cfg(test)]
pub(crate) use settings::setting;
pub(crate) use settings::{SETTINGS, default_of};

use romevi_session::{Player, PlayerId};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize},
};
use std::time::Instant;

/// Everything the players share, under the server's one lock. `L` is the server's side of each
/// seat (`crate::app::lobby::SeatLink`); the world asks it only what each game has in view.
pub(crate) struct World<L> {
    /// Every seated player, connected or in grace, by id (which is join order).
    pub(crate) players: BTreeMap<PlayerId, Player>,
    /// The seats, with the same keys as `players`.
    pub(crate) seats: BTreeMap<PlayerId, roster::Seat<L>>,
    /// The world the games must report (`LOADED`); nothing changes it yet.
    pub(crate) world_epoch: u64,
    /// The shared entities and the routing buckets.
    pub(crate) entities: entities::Registry,
    /// The id the next player gets; ids are never reused.
    pub(crate) next_player: u64,
    /// The number the next holding connection gets (never 0).
    pub(crate) next_connection: u64,
    /// Goes up at every change to the roster or to who holds a seat: sent in `STATE` and in
    /// every view's header.
    pub(crate) revision: u64,
    /// Goes up at every change to a player's pose or to the health and death their seat keeps
    /// (`Seat::standing`): with `revision` and the permissions' own, what tells the script host
    /// its list of players is still current.
    pub(crate) pose_revision: u64,
    /// Goes up when a seat changed in what the script host reads of it but the roster does not
    /// count ([`World::seat_changed`]).
    pub(crate) seats_revision: u64,
    /// Goes up with `revision` and `pose_revision`, and when a game reports free roam: what the
    /// script host reads of the players and seats may have changed. Raised under the world's
    /// lock and read without it (the hub keeps a copy), so the script host takes the lock
    /// again only when it moved.
    pub(crate) changes: Arc<AtomicU64>,
    /// The players connected now (those in their seat's grace left out), counted again at every
    /// change to the roster: read without the world's lock, as `changes` is.
    pub(crate) playing: Arc<AtomicUsize>,
    /// Goes up when who is where changed by more than steps: with the roster, when a game
    /// reports free roam and when a player changes routing bucket. Read without the world's
    /// lock, as `changes` is: voice keeps a picture of everyone's place by it.
    pub(crate) whereabouts: Arc<AtomicU64>,
    /// The resources' fight rules.
    pub(crate) fight_rules: fights::Rules,
    /// The blast referee's book: fires, burns, claims and the resources' blast rules.
    pub(crate) blasts: blasts::Book,
    /// The relationship groups resources set.
    pub(crate) relations: peds::Relations,
    /// What blocks sight (the occluder boxes), the resources' marks, and the cover checks'
    /// counts.
    pub(crate) sight: sight::Book,
    /// Where the players are, by cell: what a view is made of.
    pub(crate) player_grid: views::PlayerGrid,
    /// The looks resources gave shared vehicles.
    pub(crate) vehicle_looks: vehicles::looks::Looks,
    /// The car alarms that sound, and since when.
    pub(crate) alarms: vehicles::alarms::Alarms,
    /// The looks resources gave shared peds.
    pub(crate) ped_looks: peds::looks::Looks,
    /// The place types and game systems resources set for routing buckets and players.
    pub(crate) system_rules: features::rules::Rules,
    /// The single items resources opened or closed for players.
    pub(crate) item_rules: features::item_rules::ItemRules,
    /// Who carries whom, as resources started it (`carries`).
    pub(crate) carries: carries::Carries,
    /// The players resources made spectators, and what each one's feed follows.
    pub(crate) spectators: spectators::Spectators,
    /// Where players sit, as their games said and the server took.
    pub(crate) sits: sits::Sits,
    /// Which of the game's textures show a streamed one instead.
    pub(crate) textures: textures::Textures,
    /// The players resources fastened to a player or an entity.
    pub(crate) fastenings: fastenings::Fastenings,
    /// The game's own street events that run, and the games that may host.
    pub(crate) world_events: events::Events,
    /// Where no street event of the game may start, as the owner said.
    pub(crate) event_zones: events::Zones,
    /// The models resources keep out of the streets, and which resources keep each out.
    pub(crate) street_models: BTreeMap<u64, BTreeSet<String>>,
    /// The map's broken and looted objects, and who was told of which.
    pub(crate) map_objects: objects::map::MapObjects,
    /// The models of the games' own population, by who has them, and what their tanks take.
    pub(crate) known_models: entities::known_models::KnownModels,
    /// The models resources let games bring in as vehicles, or do not: each resource's word.
    pub(crate) proposal_models: BTreeMap<u64, BTreeMap<String, bool>>,
    /// The ammunition each weapon takes, as the players' games say.
    pub(crate) ammo_types: ammo::Types,
    /// What is left of each player's packet budgets.
    pub(crate) budgets: budgets::Budgets,
    /// What the rules found lately, so the log gets one line for many.
    pub(crate) findings: checks::Findings,
    /// Why players whose seats are free are gone, and how many left so far, by how.
    pub(crate) departures: departures::Departures,
    /// The earliest time a seat can be due to be freed (its grace over, or its wait for free
    /// roam): the seats are walked for expiry only from then (`rules::seats`). None until the
    /// first walk.
    pub(crate) next_expiry: Option<Instant>,
    /// When a sync next looks at every player's launcher lease (`Hub::expire_for_sync`).
    pub(crate) next_lease_walk: Option<Instant>,
    /// What the looks and sits of the gone were last forgotten at (`rules::Forgotten`).
    pub(crate) forgotten: rules::Forgotten,
    /// The walks of every seat for expiry so far: what the tests count.
    #[cfg(test)]
    pub(crate) expiry_walks: usize,
}

impl<L> World<L> {
    pub(crate) fn new() -> Self {
        Self {
            players: BTreeMap::new(),
            seats: BTreeMap::new(),
            world_epoch: 0,
            entities: entities::Registry::default(),
            next_player: 1,
            next_connection: 1,
            revision: 0,
            pose_revision: 0,
            seats_revision: 0,
            changes: Arc::default(),
            playing: Arc::default(),
            whereabouts: Arc::default(),
            fight_rules: fights::Rules::default(),
            blasts: blasts::Book::default(),
            relations: peds::Relations::default(),
            sight: sight::Book::default(),
            player_grid: views::PlayerGrid::default(),
            vehicle_looks: vehicles::looks::Looks::default(),
            alarms: vehicles::alarms::Alarms::default(),
            ped_looks: peds::looks::Looks::default(),
            system_rules: features::rules::Rules::default(),
            item_rules: features::item_rules::ItemRules::default(),
            carries: carries::Carries::default(),
            spectators: spectators::Spectators::default(),
            sits: sits::Sits::default(),
            textures: textures::Textures::default(),
            fastenings: fastenings::Fastenings::default(),
            world_events: events::Events::default(),
            event_zones: events::Zones::default(),
            street_models: BTreeMap::new(),
            map_objects: objects::map::MapObjects::default(),
            known_models: entities::known_models::KnownModels::default(),
            proposal_models: BTreeMap::new(),
            ammo_types: ammo::Types::default(),
            budgets: budgets::Budgets::default(),
            findings: checks::Findings::default(),
            departures: departures::Departures::default(),
            next_expiry: None,
            next_lease_walk: None,
            forgotten: rules::Forgotten::default(),
            #[cfg(test)]
            expiry_walks: 0,
        }
    }
}

/// When a rule runs, and what the server outside the world says at that time. The server makes
/// one for each call (`Hub::moment`); a test makes its own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Moment {
    /// The time.
    pub(crate) now: Instant,
    /// The server's clock: milliseconds since it started, wrapping. What views and claims carry.
    pub(crate) clock: u32,
    /// Players enter the world only once a resource spawned them (an account server, or one
    /// running resources).
    pub(crate) requires_spawn: bool,
}

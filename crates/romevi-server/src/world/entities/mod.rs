// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The registry of shared entities: what exists besides players, which player's game simulates
//! each, who sits where, and when one leaves the world. Phase 2 filled it with vehicles; phase 4
//! adds the peds and objects resources create (props, doors, pickups).
//!
//! Rules (`docs/design/SERVER-AUTHORITY.md`, sections 3.3 and 3.8):
//!
//! - **Ids** are the server's ([`EntityId`], from [`ENTITY_BASE`]), never reused while it runs.
//! - **One simulating game an entity.** Whoever has the driver's seat simulates it. After the
//!   driver leaves, their game keeps it until they are farther than [`HANDOVER_DISTANCE`] or
//!   gone; then the nearest player within [`SIMULATE_RADIUS`] takes it, or nobody and it rests
//!   where it is. A player whose game is silent for [`SILENT`] loses what it simulated.
//! - **Silent.** A game that says nothing of an entity it simulates for a few seconds loses it, with
//!   what is simulated with it, to another game near it; with none it waits, held where it is
//!   ([`silence`]). One rule for every kind.
//! - **Lost.** A game whose copy of an entity it simulates is gone (the game removed it, or
//!   could not make it) says so (`entity.lost`): the entity, with what is simulated with it,
//!   goes to another game near it, never back to one that lost it within [`LOST_BLOCK`](lost::LOST_BLOCK); one of
//!   the streets' own that no other game can take leaves the world.
//! - **Withheld.** A game that is never shown an entity (a resource hid it) does not simulate it,
//!   nor what is simulated with it: another game near does, or nobody and it stays where it is. A
//!   vehicle a player drives stays with that player's game.
//! - **Peds** are simulated by a nearby game: their simulator keeps them while within
//!   [`PED_KEEP`], and farther on, up to [`SIMULATE_RADIUS`], until another is within it and nearer by
//!   [`NEARER_BY`]; then the nearest player within [`SIMULATE_RADIUS`] takes them. A ped in a
//!   vehicle is simulated with it: by the vehicle's player driver, or, when a ped drives, the
//!   vehicle goes with its driver. Seats hold peds by their entity id.
//! - **Objects**: a physical prop is simulated as a vehicle nobody drives; a frozen prop, a
//!   door and a pickup by nobody (the server's state is all there is).
//! - **Health of a ped** is the server's: a hit is decided here (`crate::creatures`), and its
//!   simulating game's report counts only when it is lower (its own world hurt it: a fall, a
//!   fight between its peds). A death stays one.
//! - **Generations.** Each hand-over, and each change a resource makes to its state, raises the
//!   generation; a report carrying an older one is dropped. What the simulating game takes up at
//!   a new generation ([`Take`](romevi_session::entity::Take), protocol 31) is the whole body at
//!   a hand-over, and otherwise only the parts resources changed since its last report: a car
//!   whose door, heading or engine a resource changes drives on where it is.
//! - **Bounds of a report** ([`bounds`]): it moves its entity no farther than anything travels in
//!   the time since the last one, stays near its game's player, and raises no vehicle's health;
//!   the owner says whether one outside them is only logged (`entity_report_check`,
//!   `vehicle_repair_from_game`).
//! - **Wrecks.** A vehicle's health and wreck are its simulating game's word, from its reports
//!   and its explosion claims (phase 3); a wreck stays one (only a resource's change undoes it).
//! - **Seats** are the server's decisions ([`Registry::sit`], [`Registry::leave`]). A seat is
//!   given up when its player's game shows them out of every vehicle for [`UNSEATED`], once
//!   [`SEAT_GRACE`] after it was given has passed, or when the player leaves the world.
//! - **Leaving the world.** An entity nobody sits in, with no player within [`RELEVANT_RADIUS`],
//!   is abandoned; after the owner's `vehicle_abandon_seconds` it leaves the world, unless a
//!   resource keeps it ([`Orphan::Keep`]). Saving across restarts is the resources' business.
//! - **Streets** (phase 5, `world::streets`): pedestrians and traffic a game's own population
//!   made, in a cell the server gave that game to populate ([`Origin::Street`]). Their
//!   simulator is kept as any entity's, but one is handed to a game near it that simulates
//!   [`SPREAD_MARGIN`] fewer (under its limits, [`SPREAD_PER_ROUND`] a round), so a crowd's
//!   streets are spread over its games, those within keeping distance only to others as near; one whose simulator is gone goes to the least-loaded
//!   game near it, the cell's populator when as loaded. Nobody near them for
//!   [`cells::GRACE`]: they leave the world. A
//!   player who takes the wheel of one makes it theirs, as a car they brought in.
//!
//! - **Routing buckets** (`world::buckets`): every entity is in one, as every player is. Only the
//!   players of its bucket simulate it, sit in it, keep it from being abandoned or are near it;
//!   the streets' cells are each bucket's own. An entity a player's game brings in is in that
//!   player's bucket, one a resource makes in bucket 0.
//!
//! Interest uses a grid of [`CELL`]-metre squares, so finding what is near a player does not
//! walk every entity.

use std::time::Duration;

use crate::config::{MAX_SECONDS, Setting, Takes, Value, place};

/// The settings of how long entities nobody needs stay.
pub(crate) const LIFETIME_SETTINGS: &[Setting] = &[
    Setting::live(
        "vehicle_abandon_seconds",
        place("world", "vehicle_abandon_seconds"),
        Takes::Whole(0, MAX_SECONDS, " seconds"),
        Value::Whole(DEFAULT_ABANDON.as_secs()),
        module_path!(),
    ),
    Setting::live(
        "ped_dead_remove_seconds",
        place("world", "ped_dead_remove_seconds"),
        Takes::Whole(0, MAX_SECONDS, " seconds"),
        Value::Whole(DEFAULT_DEAD.as_secs()),
        module_path!(),
    ),
];

/// The settings of how many entities one resource may have.
pub(crate) const LIMIT_SETTINGS: &[Setting] = &[
    Setting::live(
        "resource_entity_limit",
        place("resources", "entity_limit"),
        Takes::Whole(0, MAX_ENTITIES as u64, ""),
        Value::Whole(DEFAULT_RESOURCE_LIMIT as u64),
        module_path!(),
    ),
    Setting::live(
        "resource_ped_limit",
        place("resources", "ped_limit"),
        Takes::Whole(0, MAX_ENTITIES as u64, ""),
        Value::Whole(DEFAULT_RESOURCE_PEDS as u64),
        module_path!(),
    ),
];

pub(crate) mod bounds;
pub(crate) mod cells;
mod door_moves;
mod entity;
mod grid;
pub(crate) mod hands;
pub(crate) mod known_models;
pub(crate) mod limits;
pub(crate) mod lost;
mod registry;
mod seats;
pub(crate) mod silence;
mod simulate;
pub(crate) mod tanks;
mod upkeep;

pub(crate) use bounds::ReportRules;
pub(crate) use entity::*;
pub(crate) use grid::*;
pub(crate) use limits::Lifetimes;
pub(crate) use registry::*;
pub(crate) use seats::*;
pub(crate) use upkeep::*;

/// The most shared entities a server keeps.
pub(crate) const MAX_ENTITIES: usize = 4096;
/// The most vehicles one player's game brought into the world that are in it at once.
pub(crate) const MAX_PROPOSED: usize = 4;
/// An entity nobody simulates is taken by the nearest player this near.
pub(crate) const SIMULATE_RADIUS: f32 = 150.0;
/// A simulating player who does not drive it gives it up when farther than this.
pub(crate) const HANDOVER_DISTANCE: f32 = 200.0;
/// No player this near, and nobody in it: the entity is abandoned.
pub(crate) const RELEVANT_RADIUS: f32 = 300.0;
/// A player whose game sent nothing for this long loses what it simulated and its seat.
pub(crate) const SILENT: Duration = Duration::from_secs(2);
/// A seat is asked for, and a vehicle proposed, from within this of it.
pub(crate) const SEAT_REACH: f32 = 10.0;
/// After a seat is given, its player has this long to get in.
pub(crate) const SEAT_GRACE: Duration = Duration::from_secs(5);
/// A seated player whose game shows them in no vehicle this long has left it.
pub(crate) const UNSEATED: Duration = Duration::from_secs(1);
/// How long an abandoned vehicle stays, unless the owner sets `vehicle_abandon_seconds`.
pub(crate) const DEFAULT_ABANDON: Duration = Duration::from_secs(600);
/// How long a dead ped lies there, unless the owner sets `ped_dead_remove_seconds`.
pub(crate) const DEFAULT_DEAD: Duration = Duration::from_secs(60);
/// How often the registry hands entities over and lets abandoned ones go.
pub(crate) const MAINTAIN_EVERY: Duration = Duration::from_millis(100);
/// A ped's simulating player keeps it while this near; farther, the nearest player takes it.
pub(crate) const PED_KEEP: f32 = 80.0;
/// Another game takes over what its simulator is too far from only when nearer by this many metres, so
/// that two games at about the same distance do not take it from each other.
pub(crate) const NEARER_BY: f32 = 20.0;
/// The most entities one resource has in the world at once, unless the owner sets
/// `resource_entity_limit`; and the most peds (`resource_ped_limit`).
pub(crate) const DEFAULT_RESOURCE_LIMIT: usize = 1024;
pub(crate) const DEFAULT_RESOURCE_PEDS: usize = 128;
/// The side of a grid cell, in metres.
pub(crate) const CELL: f32 = 128.0;
/// A game hands one of the streets' own to a game near it that simulates at least this many
/// fewer entities: a crowd's streets spread over its games, and nothing flips back and forth.
pub(crate) const SPREAD_MARGIN: usize = 4;
/// The most of the streets' own handed over in one round only to spread them.
pub(crate) const SPREAD_PER_ROUND: usize = 16;

#[cfg(test)]
mod bounds_tests;
#[cfg(test)]
mod lock_tests;
#[cfg(test)]
mod lost_tests;
#[cfg(test)]
mod silence_tests;
#[cfg(test)]
mod take_tests;
#[cfg(test)]
mod tests;

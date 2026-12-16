// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets (phase 5): pedestrians and traffic every player sees the same.
//!
//! The game makes its own population (its spawner, at the owner's `population_crowd` and
//! `population_traffic`); the server decides which game's population fills which part of the
//! map, so that two players standing together do not each bring a crowd of their own:
//!
//! - **Cells.** The map is cut into squares of [`CELL`] metres. Every cell within
//!   [`POPULATE_RADIUS`] of a player in the world has one populator: the nearest player when it
//!   was given, kept while within [`KEEP_RADIUS`] (so two players walking side by side do not
//!   trade cells at every step). A game is told its cells, and the limits, with
//!   `romevi:streets` `{on, empty, size, cells: [[x, y], ...], peds, vehicles}` whenever they
//!   change. `on` false: the streets are not shared (both cell limits 0, whatever a routing
//!   bucket says); each game keeps its own population, as before phase 5. `empty` true: the
//!   game's routing bucket has no population, so its game spawns none and removes what its own
//!   population had made (never what the server or a resource made).
//! - **Proposals.** A game proposes what its population made in its own cells
//!   (`street.propose`, at most [`MAX_STREET_PROPOSALS`] at once) and deletes what it made in
//!   cells others populate: there, it shows the others' copies. The server answers
//!   `romevi:street` `{accepted: [[reference, entity], ...], refused: [[reference, code],
//!   ...]}`, and an accepted one is an entity like any other ([`Origin::Street`]), simulated by
//!   the game that proposed it until the registry's rules hand it over: where games stand
//!   together, to the least loaded of them ([`entities::SPREAD_MARGIN`]), so that one game does
//!   not simulate a whole crowd's streets.
//! - **Acceptance.** A proposal is refused ([`Refusal`] codes) unless: the game's player is in
//!   the world and within [`REACH`] of it ([`Refusal::TooFar`]); the cell is the game's
//!   ([`Refusal::NotYours`]); its state is one ([`Refusal::State`]); no entity of its kind is
//!   within [`DUPLICATE`] metres ([`Refusal::Duplicate`]); and the cell, the game and the
//!   server are under their limits ([`Refusal::Limit`]): `street_cell_peds` and
//!   `street_cell_vehicles` a cell (12 and 8, scaled by `population_crowd` and
//!   `population_traffic`), `street_player_peds` and `street_player_vehicles` what one game
//!   simulates of them (48 and 32), and [`MAX_STREETS`] in all (half the world's entities, so
//!   resources keep room). A ped proposed in a vehicle of the same proposal sits in it, in any
//!   seat; it counts with the car, not against the pedestrians' limits (only the server's), and
//!   is refused as its car was when the car is. Parked and empty cars are proposed like any
//!   other; a parked one carries `status::PARKED`.
//! - **Cleanup.** The streets' own leave the world once no player in it has been within
//!   [`relevant`] for [`GRACE`], and a dead pedestrian or a wreck after
//!   `ped_dead_remove_seconds`, as any dead ped. Resources hear of them when a player deals
//!   with one (seats, deaths, wrecks), not of their coming and going.
//! - **Taken from the streets.** A player who takes the wheel of a street car pulls its driver
//!   out (the seat is the player's), and the car becomes theirs, as one they brought in
//!   ([`entities::MAX_PROPOSED`]).
//! - **Routing buckets** (`world::buckets`). Each bucket has its own cells, populated by its own
//!   players, and its own street entities. A bucket whose population a resource turned off has
//!   none: its games are told it is empty, with no cells ([`Limits::CLOSED`]), so each removes
//!   its own population. A bucket in `strict` lockdown takes no proposal.
//!
//! Here: who populates which cell (`cells`) and how a game's proposals are settled against the
//! registry (`settle`); the `World` methods that read the world and answer the games are
//! `world::rules::streets`, and the resources are asked in `app/questions.rs`.
mod cells;
mod settle;
#[cfg(test)]
mod tests;

use std::time::Duration;

use crate::config::{Setting, Takes, Value};
use romevi_session::entity::Kind;
use romevi_session::resource::Event;
use serde_json::json;

use crate::world::entities::limits::Limits;
use crate::world::entities::{self, CELL};

pub(crate) use cells::Cells;
pub(crate) use settle::{Answer, Asked, appearances, settle, with_their_cars};

/// A player's game populates the cells within this (from the player to the cell's nearest
/// point).
pub(crate) const POPULATE_RADIUS: f32 = 160.0;
/// A populator keeps a cell while within this of it.
pub(crate) const KEEP_RADIUS: f32 = 240.0;
/// A game proposes what is within this of its player.
pub(crate) const REACH: f32 = entities::SIMULATE_RADIUS;
/// Another entity of the kind this near is the same one.
pub(crate) const DUPLICATE: f32 = 2.0;
/// The streets' own leave this long after nobody was near.
pub(crate) const GRACE: Duration = Duration::from_secs(5);
/// The most of the streets' own in the world.
pub(crate) const MAX_STREETS: usize = entities::MAX_ENTITIES / 2;
/// The limits when the owner sets none.
pub(crate) const DEFAULT_CELL_PEDS: u16 = 12;
pub(crate) const DEFAULT_CELL_VEHICLES: u16 = 8;
pub(crate) const DEFAULT_PLAYER_PEDS: u16 = 48;
pub(crate) const DEFAULT_PLAYER_VEHICLES: u16 = 32;
/// The most the owner may set for one cell, and for one player.
const MAX_CELL_LIMIT: u64 = 64;
const MAX_PLAYER_LIMIT: u64 = 256;

/// The settings of the streets: how many of their own a cell and a player may have.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "street_cell_peds",
        Takes::Whole(0, MAX_CELL_LIMIT, ""),
        Value::Whole(DEFAULT_CELL_PEDS as u64),
        module_path!(),
    ),
    Setting::live(
        "street_cell_vehicles",
        Takes::Whole(0, MAX_CELL_LIMIT, ""),
        Value::Whole(DEFAULT_CELL_VEHICLES as u64),
        module_path!(),
    ),
    Setting::live(
        "street_player_peds",
        Takes::Whole(0, MAX_PLAYER_LIMIT, ""),
        Value::Whole(DEFAULT_PLAYER_PEDS as u64),
        module_path!(),
    ),
    Setting::live(
        "street_player_vehicles",
        Takes::Whole(0, MAX_PLAYER_LIMIT, ""),
        Value::Whole(DEFAULT_PLAYER_VEHICLES as u64),
        module_path!(),
    ),
];

pub(crate) const STREETS: &str = "romevi:streets";
/// Put to the resources for each proposal (`Streets.OnProposed`, which may refuse it):
/// `{model, kind, position}`.
pub(crate) const STREET_ENTITY: &str = "romevi:streetEntity";
pub(crate) const ANSWER: &str = "romevi:street";
/// To a game: how the streets' own it asked about look.
pub(crate) const APPEARANCE: &str = "romevi:appearance";

/// Within this of a player, one of the streets' own is still needed: a little past where the
/// views stop showing it.
pub(crate) const fn relevant(kind: Kind) -> f32 {
    match kind {
        Kind::Ped => 250.0,
        Kind::Vehicle | Kind::Object => entities::RELEVANT_RADIUS,
    }
}
/// `romevi:streets` for a game.
pub(crate) fn populate_event(cells: &[(i32, i32)], limits: Limits) -> Option<Event> {
    Event::new(
        STREETS,
        vec![json!({
            "on": limits.on(),
            "empty": limits.closed,
            "size": CELL,
            "cells": cells.iter().map(|(x, y)| [*x, *y]).collect::<Vec<_>>(),
            "peds": limits.cell_peds,
            "vehicles": limits.cell_vehicles,
        })],
    )
    .ok()
}

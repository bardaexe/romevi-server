// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets (phase 5): pedestrians and traffic every player sees the same.
//!
//! The game makes its own population (its spawner, at the owner's `population_crowd` and
//! `population_traffic`); the server decides which game's population fills which part of the
//! map, so that two players standing together do not each bring a crowd of their own:
//!
//! - **Cells.** The map is cut into squares of [`CELL`] metres. Every cell within
//!   [`POPULATE_RADIUS`](crate::world::entities::cells::POPULATE_RADIUS) of a player in the world has one populator: the nearest player when it
//!   was given, kept while within [`KEEP_RADIUS`](crate::world::entities::cells::KEEP_RADIUS) (so two players walking side by side do not
//!   trade cells at every step). A game is told its cells, and the limits, with
//!   the order `streets` `{on, empty, size, cells: [[x, y], ...], peds, vehicles}` whenever they
//!   change. `on` false: the streets are not shared (both cell limits 0, whatever a routing
//!   bucket says); each game keeps its own population, as before phase 5. `empty` true: the
//!   game's routing bucket has no population, so its game spawns none and removes what its own
//!   population had made (never what the server or a resource made).
//! - **Proposals.** A game proposes what its population made in its own cells
//!   (`street.propose`, at most [`MAX_STREET_PROPOSALS`] at once) and deletes what it made in
//!   cells others populate: there, it shows the others' copies. The server answers with
//!   the order `streetAnswer` `{accepted: [[reference, entity], ...], refused: [[reference,
//!   code], ...]}`, and an accepted one is an entity like any other ([`Origin::Street`]),
//!   simulated by the game that proposed it until the registry's rules hand it over: where games
//!   stand together, to the least loaded of them ([`entities::SPREAD_MARGIN`]), so that one game
//!   does not simulate a whole crowd's streets.
//! - **Acceptance.** A proposal is refused ([`Refusal`] codes) unless: the game's player is in
//!   the world and within [`REACH`] of it ([`Refusal::TooFar`]); the cell is the game's
//!   ([`Refusal::NotYours`]); its state is one ([`Refusal::State`]); no entity of its kind is
//!   within [`DUPLICATE`] metres ([`Refusal::Duplicate`]); and the cell, the game and the
//!   server are under their limits ([`Refusal::Limit`]): `street_cell_peds`,
//!   `street_cell_vehicles` and `street_cell_parked` a cell (12, 8 and 16, scaled by
//!   `population_crowd` and `population_traffic`), `street_player_peds`,
//!   `street_player_vehicles` and `street_player_parked` what one game simulates of them (48, 32
//!   and 64), and [`MAX_STREETS`] in all (half the world's entities, so resources keep room).
//!   Pedestrians, cars that drive and parked cars each count against their own limits
//!   ([`Lane`](crate::world::entities::limits::Lane)): a car park does not crowd the traffic out of a cell. A ped proposed in a
//!   vehicle of the same proposal sits in it, in any seat; it counts with the car, not against
//!   the pedestrians' limits (only the server's), and is refused as its car was when the car is.
//!   Parked and empty cars are proposed like any other; a parked one carries `status::PARKED`.
//!   A car faster than [`DRIVERLESS_SPEED`] with nobody of the proposal at its wheel is refused
//!   ([`Refusal::Driverless`]): it is the game's traffic before it got a driver, and the games
//!   never share it.
//! - **Cleanup.** The streets' own leave the world once no player in it has been within
//!   [`relevant`](crate::world::entities::cells::relevant) for [`GRACE`](crate::world::entities::cells::GRACE), and a dead pedestrian or a wreck after
//!   `ped_dead_remove_seconds`, as any dead ped. Resources hear of them when a player deals
//!   with one (seats, deaths, wrecks), not of their coming and going.
//! - **Taken from the streets.** A player who takes the wheel of a street car pulls its driver
//!   out (the seat is the player's), and the car becomes theirs, as one they brought in
//!   ([`entities::MAX_PROPOSED`]).
//! - **Places kept clear** (`Streets.AddClearZone`, `world::rules::street_clear`): each
//!   resource's by name, at most [`MAX_CLEAR_ZONES`](romevi_session::order::MAX_CLEAR_ZONES) in
//!   all, in every routing bucket. A pedestrian on foot proposed in one is refused
//!   ([`Refusal::Resource`]); one of the streets' own on foot, alive and not kept by a resource,
//!   that stands in one leaves the world at the registry's round; and every game in the world is
//!   told them in the order `streets` (its field `clear`, left out when there is none), also
//!   while the streets are not shared, so that its own population leaves them. Nobody in a
//!   vehicle, no player and no ped of a resource or a street event is touched.
//! - **Routing buckets** (`world::buckets`). Each bucket has its own cells, populated by its own
//!   players, and its own street entities. A bucket whose population a resource turned off has
//!   none: its games are told it is empty, with no cells ([`Limits::CLOSED`]), so each removes
//!   its own population. A bucket in `strict` lockdown takes no proposal.
//!
//! Here: who populates which cell (`world::entities::cells`, since who simulates an entity
//! follows it) and how a game's proposals are settled against the
//! registry (`settle`); the `World` methods that read the world and answer the games are
//! `world::rules::streets`, and the resources are asked in `app/questions.rs`.
#[cfg(test)]
mod driverless_tests;
#[cfg(test)]
mod far_tests;
mod settle;
#[cfg(test)]
mod tests;

use crate::config::{Setting, Takes, Value, place};
use romevi_session::order::{ClearZone, Order, Streets};

use crate::world::entities::limits::Limits;
use crate::world::entities::{self, CELL};

pub(crate) use settle::{Answer, Asked, appearances, settle, with_their_cars};

/// A game proposes what is within this of its player.
pub(crate) const REACH: f32 = entities::SIMULATE_RADIUS;
/// Another entity of the kind this near is the same one.
pub(crate) const DUPLICATE: f32 = 2.0;
/// The most of the streets' own in the world.
pub(crate) const MAX_STREETS: usize = entities::MAX_ENTITIES / 2;
/// The limits when the owner sets none.
pub(crate) const DEFAULT_CELL_PEDS: u16 = 12;
pub(crate) const DEFAULT_CELL_VEHICLES: u16 = 8;
pub(crate) const DEFAULT_PLAYER_PEDS: u16 = 48;
pub(crate) const DEFAULT_PLAYER_VEHICLES: u16 = 32;
/// The parked cars a cell, and one game, may have when the owner sets none: a car park's worth,
/// apart from the traffic.
pub(crate) const DEFAULT_CELL_PARKED: u16 = 16;
pub(crate) const DEFAULT_PLAYER_PARKED: u16 = 64;
/// A car proposed faster than this (metres a second) with nobody at its wheel is the game's
/// traffic before it got a driver; a parked car nudged in a crash moves slower.
pub(crate) const DRIVERLESS_SPEED: f32 = 2.0;
/// The most the owner may set for one cell, and for one player.
const MAX_CELL_LIMIT: u64 = 64;
const MAX_PLAYER_LIMIT: u64 = 256;

/// The settings of the streets: how many of their own a cell and a player may have.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "street_cell_peds",
        place("streets", "cell_peds"),
        Takes::Whole(0, MAX_CELL_LIMIT, ""),
        Value::Whole(DEFAULT_CELL_PEDS as u64),
        module_path!(),
    ),
    Setting::live(
        "street_cell_vehicles",
        place("streets", "cell_vehicles"),
        Takes::Whole(0, MAX_CELL_LIMIT, ""),
        Value::Whole(DEFAULT_CELL_VEHICLES as u64),
        module_path!(),
    ),
    Setting::live(
        "street_cell_parked",
        place("streets", "cell_parked"),
        Takes::Whole(0, MAX_CELL_LIMIT, ""),
        Value::Whole(DEFAULT_CELL_PARKED as u64),
        module_path!(),
    ),
    Setting::live(
        "street_player_peds",
        place("streets", "player_peds"),
        Takes::Whole(0, MAX_PLAYER_LIMIT, ""),
        Value::Whole(DEFAULT_PLAYER_PEDS as u64),
        module_path!(),
    ),
    Setting::live(
        "street_player_vehicles",
        place("streets", "player_vehicles"),
        Takes::Whole(0, MAX_PLAYER_LIMIT, ""),
        Value::Whole(DEFAULT_PLAYER_VEHICLES as u64),
        module_path!(),
    ),
    Setting::live(
        "street_player_parked",
        place("streets", "player_parked"),
        Takes::Whole(0, MAX_PLAYER_LIMIT, ""),
        Value::Whole(DEFAULT_PLAYER_PARKED as u64),
        module_path!(),
    ),
];

/// Put to the resources for each proposal (`Streets.OnProposed`, which may refuse it):
/// `{model, kind, position}`.
pub(crate) const STREET_ENTITY: &str = "romevi:streetEntity";

/// The cells a game populates and the places kept clear of the streets' pedestrians, for its
/// order.
pub(crate) fn populate_order(cells: &[(i32, i32)], limits: Limits, clear: Vec<ClearZone>) -> Order {
    Order::Streets(Streets {
        on: limits.on(),
        empty: limits.closed,
        size: CELL,
        cells: cells.to_vec(),
        peds: limits.cell_peds,
        vehicles: limits.cell_vehicles,
        clear,
    })
}

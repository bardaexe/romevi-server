// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What this game keeps of the shared streets between frames.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use romevi_session::entity::{EntityId, Kind};
use romevi_session::order::ClearZone;
use romevi_session::packet::{Appearance, ToServer};
use serde_json::Value;

use crate::game::entity as handle;

use super::cover::{Cleared, Clearing};
use super::cyclists::Cyclists;
use super::ghosts::Watch;
use super::leaving::Leaving;
use super::orders::Order;
use super::pace::Pace;

/// An entity as natives take it.
pub(super) fn handle_value(guid: u128) -> Value {
    handle(guid)
}

/// One of this game's own, proposed and not answered (or accepted and not listed yet).
#[derive(Clone, Copy, Debug)]
pub(super) struct Proposed {
    pub(super) guid: u128,
    /// Its pool handle, as the census has it.
    pub(super) handle: u32,
    pub(super) kind: Kind,
    pub(super) model: u64,
    pub(super) since: Instant,
    /// A parked car.
    pub(super) parked: bool,
    /// For someone in a car of the same proposal: the car's reference.
    pub(super) car: Option<u32>,
}

/// One of this game's own being deleted.
#[derive(Clone, Copy, Debug)]
pub(super) struct Deleting {
    pub(super) guid: u128,
    pub(super) since: Instant,
    /// Made the framework's and deleted again.
    pub(super) again: bool,
}

/// How the deletions went, for the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Deletions {
    pub(super) first: u32,
    pub(super) again: u32,
    pub(super) stuck: u32,
    /// Queued for deletion, then found to be the framework's own (a stand-in or copy that was
    /// being made): left alone.
    pub(super) spared: u32,
}

#[derive(Default)]
pub(super) struct Streets {
    pub(super) orders: VecDeque<Order>,
    pub(super) outgoing: Vec<ToServer>,
    pub(super) on: bool,
    /// The routing bucket has no population: the game spawns none.
    pub(super) empty: bool,
    pub(super) size: f32,
    pub(super) cells: BTreeSet<(i32, i32)>,
    /// The places the game's own pedestrians on foot are kept out of (`super::clear`).
    pub(super) clear: Vec<ClearZone>,
    pub(super) references: u32,
    pub(super) proposed: BTreeMap<u32, Proposed>,
    /// Accepted, waiting for the views to list them.
    pub(super) accepted: Vec<(EntityId, Proposed)>,
    /// This game's own the server would not take (or that cannot be proposed), by pool handle,
    /// and since when.
    pub(super) own: BTreeMap<u32, Instant>,
    /// The game's ambient population the last census found, by pool handle: what two censuses
    /// in a row agree on is dealt with.
    pub(super) seen: BTreeSet<u32>,
    /// Deleted, and not gone yet, by pool handle.
    pub(super) deleting: BTreeMap<u32, Deleting>,
    /// What two deletions did not remove: left alone.
    pub(super) stuck: BTreeSet<u32>,
    /// This game's own waiting for a copy to stand for it before it is deleted, by pool handle
    /// (`super::cover`).
    pub(super) clearing: BTreeMap<u32, Clearing>,
    /// This game's own queued to go once nothing holds on to it, by pool handle
    /// (`super::leaving`).
    pub(super) leaving: BTreeMap<u32, Leaving>,
    /// How what waited for a copy went, for the log.
    pub(super) cleared: Cleared,
    /// The cars of the game's traffic that move with nobody in them (`super::ghosts`).
    pub(super) ghosts: Watch,
    pub(super) deletions: Deletions,
    /// Street drivers this game was told to drive about, by generation.
    pub(super) driving: BTreeMap<EntityId, u32>,
    /// The street cars whose drivers were told a fast road's speed (`super::pace`).
    pub(super) pace: Pace,
    /// The streets' cyclists, who are never told to drive about (`super::cyclists`).
    pub(super) cyclists: Cyclists,
    /// Street entities the player dealt with (telemetry, once each).
    pub(super) dealt: BTreeSet<(EntityId, i32)>,
    pub(super) dressing: Dressing,
    pub(super) reset: bool,
    /// Whether this game build has the plate's layout (`romevi_game::entities::number_plate`);
    /// asked the first time a car is proposed.
    pub(super) plates: Option<bool>,
}

/// The copies of the streets' own made to look as the entity their game proposed.
#[derive(Default)]
pub(super) struct Dressing {
    /// What the server said, by shared entity.
    pub(super) known: BTreeMap<EntityId, Appearance>,
    /// Asked about, and when.
    pub(super) asked: BTreeMap<EntityId, Instant>,
    /// The copy an appearance was given to, by shared entity.
    pub(super) dressed: BTreeMap<EntityId, u128>,
    /// Outfits put on, and outfits the game refused (one it does not know), for the log.
    pub(super) worn: u32,
    pub(super) refused: u32,
}

pub(super) static STATE: LazyLock<Mutex<Streets>> = LazyLock::new(Mutex::default);

pub(super) fn cell_of(at: [f32; 3], size: f32) -> (i32, i32) {
    ((at[0] / size).floor() as i32, (at[1] / size).floor() as i32)
}

pub(super) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

pub(crate) fn guid(entity: &Value) -> Option<u128> {
    u128::from_str_radix(entity.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

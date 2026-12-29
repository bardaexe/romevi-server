// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies of the shared vehicles in this game, the cars of the player's own it keeps, and
//! the copies' entries in the registry.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{self, EntityId, Report};
use romevi_session::packet::ToServer;
use serde_json::Value;

use crate::game::{Game, making};
use crate::platform::recycle::Ownership;
use crate::platform::telemetry::Entity;
use crate::world::registry;

use super::controls::Written;
use super::craft::{Craft, Kept};
use super::doors_there::DoorsThere;
use super::orders::Order;
use super::shown::{HeldDoors, Shown};
use super::track::Track;
use super::wake::Waking;

/// This game's copy of a shared vehicle.
pub(super) struct Copy {
    pub(super) model: u64,
    pub(super) body: making::Body,
    /// Where the views have it: while its body is being made the streets sweep nothing near.
    pub(super) place: [f32; 3],
    /// The car this game proposed: the player's own, not made here.
    pub(super) adopted: bool,
    /// This game simulates it.
    pub(super) simulating: Option<bool>,
    /// This game was just given it by another, and has not taken up its state yet.
    pub(super) taken_over: bool,
    /// The generation this game took up.
    pub(super) generation: u32,
    /// Shown as a wreck here.
    pub(super) wrecked: bool,
    /// The doors it opened or shut for the server, still swinging, while this game simulates it.
    pub(super) held: HeldDoors,
    /// The doors it has (protocol 42), as last read.
    pub(super) doors: DoorsThere,
    /// How it follows its driver's car, and what it shows of it.
    pub(super) following: Following,
    /// The script of the street event this game hosts moves it: the framework only reports it.
    pub(super) scripted: bool,
}

/// What a copy keeps of following its driver's car between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Following {
    /// How well it follows, for the log.
    pub(super) track: Track,
    /// What it shows of its driver's car (lights, doors), as last written or read.
    pub(super) shown: Shown,
    /// What kind of craft it is, once the game said.
    pub(super) craft: Option<Craft>,
    /// A boat's anchor, an aircraft's blades.
    pub(super) kept: Kept,
    /// How its driver's controls were last written to it.
    pub(super) controls: Written,
    /// When it was woken while asleep, and its driver's speed then.
    pub(super) waking: Waking,
}

#[derive(Default)]
pub(super) struct Vehicles {
    pub(super) orders: VecDeque<Order>,
    pub(super) outgoing: Vec<ToServer>,
    pub(super) reports: Vec<Report>,
    pub(super) copies: BTreeMap<EntityId, Copy>,
    /// Stand-ins seated in copies.
    pub(super) riders: BTreeMap<PlayerId, (u128, i8)>,
    /// The other players' ways into and out of their seats (`super::ways`).
    pub(super) ways: super::ways::Ways,
    /// The car proposed and not answered: its reference, the car and its model, when.
    pub(super) proposal: Option<(u32, u128, u64, Instant)>,
    pub(super) references: u32,
    /// Cars the server would not take, or let go of: not proposed again.
    pub(super) kept: BTreeSet<u128>,
    /// The seat asked for and not answered.
    pub(super) asked: Option<(EntityId, i8, Instant)>,
    /// The passenger seat asked for in place of one another player holds (`super::board`), and
    /// when: put in when granted.
    pub(super) boarding: Option<(EntityId, i8, Instant)>,
    /// The seat a resource puts the player in, and since when: carried out once the vehicle is in
    /// this game (`super::board::place`).
    pub(super) placing: Option<(EntityId, i8, Instant)>,
    /// Since when the game shows the player out of the vehicle the server seats them in, and
    /// whether the server was told.
    pub(super) out: Option<(Instant, bool)>,
    /// The session ended: copies go.
    pub(super) reset: bool,
    /// Cars of the player's own let go of when they left the view, and when (the latest few).
    pub(super) released: VecDeque<(u128, Instant)>,
    /// The player changed routing bucket: what this game brought in is the old bucket's.
    pub(super) moved: bool,
    /// The copies this game simulated that went from the game, with the generation the server
    /// was told of (`making::lost`).
    pub(super) lost: BTreeMap<EntityId, u32>,
    /// What this game did with each copy's radio (`super::radio`), and when it last looked.
    pub(super) radios: BTreeMap<EntityId, super::radio::Tuning>,
    pub(super) radio_checked: Option<Instant>,
    /// The copies this game made traffic give way to (`super::emergency`).
    pub(super) yielding: super::emergency::Yielding,
    /// What this game put on each copy of what the server keeps of its vehicle
    /// (`super::state`): its engine lock, dirt and plate.
    pub(super) states: super::state::States,
    /// What this game broke and repaired on each copy (`super::condition`).
    pub(super) conditions: super::condition::Conditions,
    /// What this game knows of each copy's alarm (`super::alarm`).
    pub(super) alarms: super::alarm::Alarms,
    /// Under which framework script thread the copies were made its own ([`own_again`]).
    pub(super) ownership: Ownership,
}

pub(super) static VEHICLES: LazyLock<Mutex<Vehicles>> = LazyLock::new(Mutex::default);

/// This feature's entries in the registry: every copy (its entity, whether this game simulates
/// it, its place while its body is being made ([`making::Body::making`])), the stand-ins seated in
/// copies, the cars kept.
pub(super) fn publish(vehicles: &Vehicles) {
    let copies = vehicles
        .copies
        .iter()
        .map(|(id, copy)| {
            let entry = registry::Entry {
                live: copy.body.live(),
                simulating: copy.simulating == Some(true),
                making: copy.body.making().then_some(copy.place),
            };
            (*id, entry)
        })
        .collect();
    registry::write_vehicles(
        copies,
        vehicles.riders.clone(),
        vehicles.kept.iter().copied().collect(),
    );
    registry::write_ways(vehicles.ways.players());
}

/// The game ended the framework's script thread, and what the thread made its own went with it:
/// each copy is made the new thread's own again, as when who simulates it changes.
pub(super) fn own_again(vehicles: &mut Vehicles) {
    if !vehicles.ownership.renewed() {
        return;
    }
    for copy in vehicles.copies.values_mut() {
        copy.simulating = None;
    }
}

/// The shared vehicle a game entity is the copy of.
pub(super) fn shared(guid: u128) -> Option<EntityId> {
    VEHICLES
        .lock()
        .ok()?
        .copies
        .iter()
        .find(|(_, copy)| copy.body.live() == Some(guid))
        .map(|(id, _)| *id)
}

/// `entity` (as natives give it) as telemetry names it: the shared vehicle's id, or 0.
pub(crate) fn telemetry_entity(entity: &Value) -> Entity {
    Entity::Vehicle(guid(entity).and_then(shared).map_or(0, EntityId::get))
}

/// A car of this game's own traffic the server took for the shared streets (phase 5,
/// `crate::world::streets`): it becomes the copy of shared vehicle `id`. When a copy was
/// already being made for it, the game's own car goes instead. False: it went.
pub(crate) fn adopt(game: &Game, id: EntityId, guid: u128, model: u64) -> bool {
    let Ok(mut vehicles) = VEHICLES.lock() else {
        return false;
    };
    let copy = vehicles.copies.entry(id).or_insert_with(|| Copy {
        model,
        body: making::Body::Resting(0),
        place: [0.0; 3],
        adopted: false,
        simulating: None,
        taken_over: false,
        generation: 0,
        wrecked: false,
        held: HeldDoors::default(),
        doors: DoorsThere::default(),
        following: Following::default(),
        scripted: false,
    });
    let adopted = match copy.body {
        making::Body::Loading { .. } | making::Body::Resting(_) => {
            copy.body = making::Body::Live(guid);
            true
        }
        making::Body::Live(own) if own == guid => true,
        _ => {
            game.delete(guid);
            false
        }
    };
    publish(&vehicles);
    adopted
}

/// Shared vehicle `shared` is `guid`, which the script of the street event this game hosts moves
/// (`crate::world::events`): it is the copy, and only reported. A copy that was made for it
/// goes; one being made is waited for.
pub(crate) fn leave_to_script(game: &Game, shared: &entity::Shared, guid: u128) {
    let Ok(mut vehicles) = VEHICLES.lock() else {
        return;
    };
    let copy = vehicles
        .copies
        .entry(shared.id)
        .or_insert_with(|| super::tick::new_copy(shared));
    match copy.body {
        making::Body::Live(own) if own == guid => {}
        making::Body::Live(made) => game.delete(made),
        making::Body::Loading { .. } | making::Body::Resting(_) => {}
        _ => return,
    }
    copy.body = making::Body::Live(guid);
    copy.scripted = true;
    publish(&vehicles);
}

pub(super) fn guid(entity: &Value) -> Option<u128> {
    u128::from_str_radix(entity.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

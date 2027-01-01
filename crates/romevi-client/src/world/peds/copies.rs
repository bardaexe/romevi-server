// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies of the shared peds in this game, their entries in the registry, adoption from the
//! streets, and the server's damage orders.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use romevi_session::entity::{self, Body as State, EntityId, PedDetail, Report, Take, ped};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use crate::game::arming::Armed;
use crate::game::motion::Kept;
use crate::game::native;
use crate::game::settling::Settling;
use crate::game::{Game, entity as handle, making};
use crate::platform::recycle::Ownership;
use crate::platform::telemetry::{self, Entity, Record};
use crate::world::look::worn::Worn;
use crate::world::registry;

use super::relations::{Applied, Wanted};
use super::riding::Riding;

/// This game's copy of a shared ped.
pub(super) struct Copy {
    pub(super) model: u64,
    pub(super) body: making::Body,
    /// Where the views have it: while its body is being made the streets sweep nothing near.
    pub(super) place: [f32; 3],
    pub(super) simulating: Option<bool>,
    pub(super) generation: u32,
    /// Of the generation's health and armour, what is still to be set, once its ped may be
    /// written to ([`Copy::settling`]).
    pub(super) heal: Take,
    /// Its ped's wait before its health is written (`crate::game::settling`).
    pub(super) settling: Settling,
    /// Since when the game keeps no records for its ped (`super::records`).
    pub(super) bare: Option<Instant>,
    /// The detail last applied.
    pub(super) applied: Option<PedDetail>,
    /// The task number started here, when, and whether its end was told.
    pub(super) task: Option<(u16, Instant, bool)>,
    /// Whom that task is about (followed, fought, fled from), as this game has them.
    pub(super) about: Option<u128>,
    /// The task a copy another game simulates runs here plays beside its walk (`super::shown`).
    pub(super) beside: bool,
    /// Shown dead here.
    pub(super) dead: bool,
    /// Dead, and the server shows it alive again since when.
    pub(super) rising: crate::game::limp::Rising,
    /// The vehicle copy and seat it was put in.
    pub(super) seated: Option<(u128, i8)>,
    /// A copy another game simulates: what is kept to move it from frame to frame.
    pub(super) tasked: Option<Kept>,
    /// The server's weapon, given to this game's ped or being given.
    pub(super) armed: Armed,
    /// The script of the street event this game hosts moves it: the framework only reports it.
    pub(super) scripted: bool,
    /// Riding with a player: the seats asked for and taken.
    pub(super) riding: Riding,
    /// The skin a resource gave it, as this game's ped is dressed in it.
    pub(super) worn: Worn,
    /// Dead, and given a health by the server: under which generation, and since when.
    pub(super) reviving: Option<(u32, Instant)>,
    /// Falling, and leaving its seat (`super::falls`).
    pub(super) falls: super::falls::Falls,
    /// Its fall on a resource's request, while this game simulates it (`super::knock_down`).
    pub(super) knocked: super::knock_down::Fall,
    /// The fight style last given here, and to which ped of this game (`super::fights`).
    pub(super) fight_style: Option<(u128, u32)>,
    /// Whether it is drawn (`super::seen`).
    pub(super) seen: super::seen::Seen,
}

impl Copy {
    /// The copy of a ped of `model` at `place`, new to this game.
    pub(super) fn new(model: u64, body: making::Body, place: [f32; 3]) -> Self {
        Self {
            model,
            body,
            place,
            simulating: None,
            generation: 0,
            heal: Take::NONE,
            settling: Settling::default(),
            bare: None,
            applied: None,
            task: None,
            about: None,
            beside: false,
            dead: false,
            rising: Default::default(),
            seated: None,
            tasked: None,
            armed: Armed::Unarmed,
            scripted: false,
            riding: Riding::default(),
            worn: None,
            reviving: None,
            falls: Default::default(),
            knocked: Default::default(),
            fight_style: None,
            seen: Default::default(),
        }
    }
}

#[derive(Default)]
pub(super) struct Peds {
    pub(super) outgoing: Vec<ToServer>,
    pub(super) reports: Vec<Report>,
    pub(super) copies: BTreeMap<EntityId, Copy>,
    /// The server's relationship table, as last received (none: no session, or none yet).
    pub(super) relations: Option<Wanted>,
    /// What this game applied of it, and what to put back.
    pub(super) related: Applied,
    pub(super) reset: bool,
    /// The copies this game simulated that went from the game, with the generation the server
    /// was told of (`making::lost`).
    pub(super) lost: BTreeMap<EntityId, u32>,
    /// Under which framework script thread the copies were made its own ([`own_again`]).
    pub(super) ownership: Ownership,
}

pub(super) static PEDS: LazyLock<Mutex<Peds>> = LazyLock::new(Mutex::default);

/// The game ended the framework's script thread, and what the thread made its own went with it:
/// each copy is made the new thread's own again, as when who simulates it changes.
pub(super) fn own_again(peds: &mut Peds) {
    if !peds.ownership.renewed() {
        return;
    }
    for copy in peds.copies.values_mut() {
        copy.simulating = None;
    }
}

/// This feature's entries in the registry: every copy, its entity, whether this game simulates
/// it, and its place while its body is being made ([`making::Body::making`]).
pub(super) fn publish(peds: &Peds) {
    let copies = peds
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
    registry::write_peds(copies);
}

/// A pedestrian of this game's own population the server took for the shared streets (phase 5,
/// `crate::world::streets`): it becomes the copy of shared ped `id`. When a copy was already
/// being made for it, the game's own pedestrian goes instead. False: it went.
pub(crate) fn adopt(game: &Game, id: EntityId, guid: u128, model: u64) -> bool {
    let Ok(mut peds) = PEDS.lock() else {
        return false;
    };
    let copy = peds
        .copies
        .entry(id)
        .or_insert_with(|| Copy::new(model, making::Body::Resting(0), [0.0; 3]));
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
    publish(&peds);
    adopted
}

/// Shared ped `shared` is `guid`, which the script of the street event this game hosts moves
/// (`crate::world::events`): it is the copy, and only reported. A copy that was made for it
/// goes; one being made is waited for.
pub(crate) fn leave_to_script(game: &Game, shared: &entity::Shared, guid: u128) {
    let Ok(mut peds) = PEDS.lock() else {
        return;
    };
    let copy = super::tick::copy_of(&mut peds.copies, shared);
    match copy.body {
        making::Body::Live(own) if own == guid => {}
        making::Body::Live(made) => game.delete(made),
        making::Body::Loading { .. } | making::Body::Resting(_) => {}
        _ => return,
    }
    copy.body = making::Body::Live(guid);
    copy.scripted = true;
    publish(&peds);
}

/// A server damage order for ped `id`: its health here, its armour the server's (on every copy:
/// the server keeps it, and this build has no native that reads it), and at 0 its death (run
/// inside `hooks::ordered`, by `crate::combat::fight`).
pub(crate) fn damaged(
    game: &Game,
    id: EntityId,
    (health, armour): (f32, Option<f32>),
    dead: bool,
    killer: &Value,
) {
    let Ok(mut peds) = PEDS.lock() else { return };
    let Some(copy) = peds.copies.get_mut(&id) else {
        return;
    };
    let Some(guid) = copy.body.live() else { return };
    let ped = handle(guid);
    if dead {
        if !copy.dead {
            copy.dead = true;
            kill(game, &ped, killer);
        }
        return;
    }
    if copy.simulating == Some(true) {
        game.run(
            native!("SET_ENTITY_HEALTH"),
            &[
                ped.clone(),
                json!(health.round() as i64),
                killer.clone(),
                json!(false),
                json!(false),
            ],
        );
    }
    if let Some(armour) = armour {
        game.run(
            native!("SET_PED_ARMOUR"),
            &[ped, json!((armour.round() as i64).max(0))],
        );
    }
}

pub(super) fn kill(game: &Game, ped: &Value, killer: &Value) {
    game.run(
        native!("SET_ENTITY_INVINCIBLE"),
        &[ped.clone(), json!(false)],
    );
    game.run(
        native!("SET_ENTITY_HEALTH"),
        &[
            ped.clone(),
            json!(0),
            killer.clone(),
            json!(false),
            json!(false),
        ],
    );
}

pub(super) fn record(decision: u16, id: EntityId, value: f32, code: u32) {
    telemetry::record(Record::Decision {
        decision,
        entity: Entity::Ped(id.get()),
        weapon: 0,
        value,
        code,
    });
}

/// A ped's state as the game has it. Armour is not readable in this build: the server's is
/// kept.
pub(super) fn state(game: &Game, ped: &Value, server: &State) -> Option<State> {
    let position = game.vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)])?;
    let heading = game
        .float(native!("GET_ENTITY_HEADING"), std::slice::from_ref(ped))
        .unwrap_or(0.0)
        .to_degrees();
    let velocity = game
        .vector(
            native!("GET_ENTITY_SPEED_VECTOR"),
            &[ped.clone(), json!(false)],
        )
        .unwrap_or_default();
    let health = game
        .int(native!("GET_ENTITY_HEALTH"), std::slice::from_ref(ped))
        .map_or(server.engine, |h| h as f32)
        .clamp(0.0, ped::MAX_HEALTH);
    let mut flags = server.flags & ped::DEAD;
    if health <= 0.0 || game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)]) {
        flags |= ped::DEAD;
    }
    let state = State {
        position,
        rotation: [0.0, 0.0, heading],
        velocity,
        engine: health,
        body: server.body,
        flags,
        doors: 0,
        inputs: Default::default(),
    };
    state.valid().then_some(state)
}

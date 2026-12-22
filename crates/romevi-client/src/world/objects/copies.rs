// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies of the shared objects in this game, their entries in the registry, and a copy made
//! and the server's word on it applied.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use romevi_game::spawn::Creation;
use romevi_session::entity::{Body as State, EntityId, ObjectDetail, Report, object_flag};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use crate::game::local::ROTATION_ORDER;
use crate::game::motion;
use crate::game::native;
use crate::game::{Game, entity as handle};
use crate::platform::telemetry::{self, Entity, Record, decision};
use crate::world::registry;

use super::doors::door;
use super::orders::Answer;

/// Frames a model may take to load.
pub(super) const LOAD_FRAMES: u32 = 300;

/// Object creations started in one frame.
pub(super) const STARTS_PER_FRAME: usize = 1;

/// This game's copy of a shared object.
pub(super) enum Body {
    Loading(u32),
    /// The game's creation task, polled each frame.
    Creating(Creation),
    Live(u128),
    /// A door: the game's own, found by its hash.
    Door,
    Failed,
}

pub(super) struct Copy {
    pub(super) body: Body,
    pub(super) simulating: Option<bool>,
    pub(super) generation: u32,
    pub(super) applied: Option<ObjectDetail>,
    /// A door: open past [`OPENED`] when last looked at.
    pub(super) open: bool,
    /// A door the server locks: the game's door (`_SET_DOOR_LOCK_STATE`'s first argument), so
    /// the pass that opens the story's doors leaves it locked (`crate::world::systems`).
    pub(super) locked_door: Option<u64>,
}

#[derive(Default)]
pub(super) struct Objects {
    pub(super) answers: VecDeque<Answer>,
    pub(super) outgoing: Vec<ToServer>,
    pub(super) reports: Vec<Report>,
    pub(super) copies: BTreeMap<EntityId, Copy>,
    /// The pickup claimed and not answered, and when.
    pub(super) claimed: Option<(EntityId, Instant)>,
    pub(super) reset: bool,
}

pub(super) static OBJECTS: LazyLock<Mutex<Objects>> = LazyLock::new(Mutex::default);

/// The doors the server locks now, as the game names them.
pub(crate) fn locked_doors() -> Vec<u64> {
    let Ok(objects) = OBJECTS.lock() else {
        return Vec::new();
    };
    objects
        .copies
        .values()
        .filter_map(|copy| copy.locked_door)
        .collect()
}

/// This feature's entries in the registry: the copies that are made, with their objects.
pub(super) fn publish(objects: &Objects) {
    let copies = objects
        .copies
        .iter()
        .filter_map(|(id, copy)| match copy.body {
            Body::Live(guid) => Some((*id, guid)),
            _ => None,
        })
        .collect();
    registry::write_objects(copies);
}

pub(super) fn record(decision: u16, id: EntityId, value: f32, code: u32) {
    telemetry::record(Record::Decision {
        decision,
        entity: Entity::Object(id.get()),
        weapon: 0,
        value,
        code,
    });
}

/// A prop's state as the game has it.
pub(super) fn state(game: &Game, object: &Value) -> Option<State> {
    let state = State {
        position: game.vector(native!("GET_ENTITY_COORDS"), &[object.clone(), json!(true)])?,
        rotation: game
            .vector(
                native!("GET_ENTITY_ROTATION"),
                &[object.clone(), json!(ROTATION_ORDER)],
            )
            .unwrap_or_default(),
        velocity: game
            .vector(
                native!("GET_ENTITY_SPEED_VECTOR"),
                &[object.clone(), json!(false)],
            )
            .unwrap_or_default(),
        engine: 0.0,
        body: 0.0,
        flags: 0,
        doors: 0,
        inputs: Default::default(),
    };
    state.valid().then_some(state)
}

/// Start a prop's copy of `model` (its 64-bit key) at `position`: `VI_CREATE_OBJECT_ASYNC`
/// with the calling program's token for the object task type, as `romevi_game::spawn` makes
/// peds and vehicles (docs/design/NATIVES-TRACED.md). The object is in the task some frames
/// later ([`made`]).
pub(super) fn create(game: &Game, model: u64, position: [f32; 3]) -> Body {
    // SAFETY: `Game` is only made inside the script scope on the main thread.
    match unsafe { Creation::object(game.image(), model, position) } {
        Ok(creation) => Body::Creating(creation),
        Err(error) => {
            tracing::warn!("a shared object could not be made: {error}");
            Body::Failed
        }
    }
}

/// A prop's copy just made: the framework's own, where the views have it.
pub(super) fn made(game: &Game, guid: u128, position: [f32; 3], heading: f32) {
    let object = handle(guid);
    game.run(
        native!("SET_ENTITY_AS_MISSION_ENTITY"),
        &[object.clone(), json!(true), json!(true)],
    );
    motion::put(game, &object, position, heading);
}

/// Apply what the server decided of a copy: frozen, hidden, a door's lock. False when a door is
/// not found yet, or the prop's copy is not made yet (it is tried again).
pub(super) fn apply(
    game: &Game,
    id: EntityId,
    copy: &mut Copy,
    model: u64,
    position: [f32; 3],
    detail: &ObjectDetail,
) -> bool {
    let before = copy.applied.as_ref().map(|before| before.flags);
    let changed = |flag: u8| before.is_none_or(|flags| (flags ^ detail.flags) & flag != 0);
    match copy.body {
        Body::Door => {
            if changed(object_flag::LOCKED) {
                let Some(door) = door(game, model, position) else {
                    return false;
                };
                let locked = detail.flags & object_flag::LOCKED != 0;
                copy.locked_door = door.as_i64().filter(|_| locked).map(|door| door as u64);
                game.run(
                    native!("_SET_DOOR_LOCK_STATE"),
                    &[door, json!(i32::from(locked))],
                );
                record(decision::DOOR_STATE, id, if locked { 1.0 } else { 0.0 }, 0);
            }
        }
        Body::Live(guid) => {
            let object = handle(guid);
            if changed(object_flag::FROZEN) {
                let frozen = detail.flags & object_flag::FROZEN != 0;
                game.run(
                    native!("FREEZE_ENTITY_POSITION"),
                    &[object.clone(), json!(frozen)],
                );
            }
            if changed(object_flag::HIDDEN) {
                let shown = detail.flags & object_flag::HIDDEN == 0;
                game.run(
                    native!("SET_ENTITY_VISIBLE"),
                    &[object.clone(), json!(shown)],
                );
            }
            if changed(object_flag::HIDDEN | object_flag::NO_COLLISION) {
                let solid = detail.flags & (object_flag::HIDDEN | object_flag::NO_COLLISION) == 0;
                game.run(
                    native!("SET_ENTITY_COLLISION"),
                    &[object, json!(solid), json!(solid), json!(true)],
                );
            }
        }
        Body::Loading(_) | Body::Creating(_) | Body::Failed => return false,
    }
    true
}

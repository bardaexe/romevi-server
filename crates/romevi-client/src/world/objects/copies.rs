// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The copies of the shared objects in this game, their entries in the registry, and a copy made
//! and the server's word on it applied.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use romevi_game::spawn::Creation;
use romevi_session::entity::{self, Body as State, EntityId, ObjectDetail, Report, object_flag};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use crate::game::angles;
use crate::game::model_hold::ModelHold;
use crate::game::motion;
use crate::game::native;
use crate::game::{Game, entity as handle};
use crate::platform::recycle::Ownership;
use crate::platform::telemetry::{self, Entity, Record};
use crate::world::registry;

use super::orders::Answer;

/// Frames a model may take to load.
pub(super) const LOAD_FRAMES: u32 = 300;

/// Object creations started in one frame.
pub(super) const STARTS_PER_FRAME: usize = 1;

/// This game's copy of a shared object.
pub(super) enum Body {
    /// Its model loading, for these frames; held until the prop is made or given up.
    Loading(u32, ModelHold),
    /// The game's creation task, polled each frame; the model held until it is done.
    Creating(
        Creation,
        #[allow(
            dead_code,
            reason = "kept for its drop: the model stays held until the creation is done"
        )]
        ModelHold,
    ),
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
    /// A door: how this game has it, by the server's word.
    pub(super) door: super::held::Door,
    /// The script of the street event this game hosts moves it: the framework only reports it.
    pub(super) scripted: bool,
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
    /// Under which framework script thread the copies were made its own ([`own_again`]).
    pub(super) ownership: Ownership,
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
        .filter_map(|copy| copy.door.locked_door())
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

/// Shared object `shared` is `guid`, which the script of the street event this game hosts made
/// (`crate::world::events`): it is the copy, and only reported. A copy that was made for it
/// goes; one being made is waited for.
pub(crate) fn leave_to_script(game: &Game, shared: &entity::Shared, guid: u128) {
    let (Ok(mut objects), Some(detail)) = (OBJECTS.lock(), shared.detail.object()) else {
        return;
    };
    let copy = super::tick::copy_of(&mut objects.copies, shared, detail);
    match copy.body {
        Body::Live(own) if own == guid => {}
        Body::Live(made) => game.delete(made),
        Body::Loading(..) | Body::Failed => {}
        Body::Creating(..) | Body::Door => return,
    }
    copy.body = Body::Live(guid);
    copy.scripted = true;
    publish(&objects);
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
        rotation: angles::rotation(game, object).unwrap_or_default(),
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
/// later ([`made`]). `hold` keeps the model loaded until the creation is done.
pub(super) fn create(game: &Game, model: u64, position: [f32; 3], hold: ModelHold) -> Body {
    // SAFETY: `Game` is only made inside the script scope on the main thread.
    match unsafe { Creation::object(game.image(), model, position) } {
        Ok(creation) => Body::Creating(creation, hold),
        Err(error) => {
            tracing::warn!("a shared object could not be made: {error}");
            Body::Failed
        }
    }
}

/// A prop's copy just made: the framework's own, where the views have it, turned `heading`
/// (radians).
pub(super) fn made(game: &Game, guid: u128, position: [f32; 3], heading: f32) {
    let object = handle(guid);
    own(game, &object);
    motion::put(game, &object, position, heading);
}

/// The game ended the framework's script thread, and what the thread made its own went with it:
/// each prop's copy is made the new thread's own again. What an event's script made stays the
/// script's, and a door is the map's.
pub(super) fn own_again(game: &Game, objects: &mut Objects) {
    if !objects.ownership.renewed() {
        return;
    }
    for copy in objects.copies.values().filter(|copy| !copy.scripted) {
        if let Body::Live(guid) = copy.body {
            own(game, &handle(guid));
        }
    }
}

/// A prop's copy is the framework's own: its script thread's mission entity.
fn own(game: &Game, object: &Value) {
    game.run(
        native!("SET_ENTITY_AS_MISSION_ENTITY"),
        &[object.clone(), json!(true), json!(true)],
    );
}

/// Apply what the server decided of a prop's copy: frozen, hidden, solid. False when the copy is
/// not made yet (it is tried again). A door has its own step ([`super::held`]).
pub(super) fn apply(game: &Game, copy: &mut Copy, detail: &ObjectDetail) -> bool {
    let before = copy.applied.as_ref().map(|before| before.flags);
    let changed = |flag: u8| before.is_none_or(|flags| (flags ^ detail.flags) & flag != 0);
    match copy.body {
        Body::Door => {}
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
        Body::Loading(..) | Body::Creating(..) | Body::Failed => return false,
    }
    true
}

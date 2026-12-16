// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared objects, this game's side (phase 4): props, doors and pickups resources create on the
//! server (`romevi-server` `props.rs`).
//!
//! - **Props.** Every shared prop the views list gets a copy here, made with the game's own
//!   object creation (`romevi_game::spawn`, a task polled each frame). A frozen one
//!   stays where the server has it; a physical one is the simulating game's to move, which
//!   reports it with each sync, and every other game puts its copy where the views have it.
//! - **Doors.** A door of the map: the resource names it by its model and
//!   position (or by the game's own hash for it), and its lock is applied here
//!   (`_SET_DOOR_LOCK_STATE`) whenever the server's word changes. The player opening one near
//!   them is recorded for telemetry.
//! - **Pickups.** A copy like a frozen prop, hidden while taken. The local player within
//!   [`REACH`] of one, on foot and alive, claims it (`pickup.take`); the server answers
//!   `romevi:pickup`, and what it gives is the resource's.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use romevi_game::spawn::{Creation, Progress};
use romevi_session::PlayerId;
use romevi_session::entity::{
    self, Body as State, EntityId, ObjectDetail, PackedBody, Report, Role, object_flag,
};
use romevi_session::packet::ToServer;
use romevi_session::resource::Event;
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::motion;
use crate::game::{Game, entity as handle};
use crate::telemetry::{self, Entity, Record, act, decision};
use crate::world::registry;

const PICKUP: &str = "romevi:pickup";
/// The local player claims a pickup from within this (the server allows a little more).
pub(crate) const REACH: f32 = 1.5;
/// A claim not answered is made again after this.
const CLAIM_AGAIN: Duration = Duration::from_secs(2);
/// A door counts as opened past this share of its swing.
const OPENED: f32 = 0.1;
/// Doors are watched for the player opening them within this.
const DOOR_NEAR: f32 = 3.0;
/// A door's object is looked for within this of the door's position.
const DOOR_SEARCH: f32 = 2.0;
/// Frames a model may take to load.
const LOAD_FRAMES: u32 = 300;
/// Object creations started in one frame.
const STARTS_PER_FRAME: usize = 1;
/// Answers kept between frames.
const KEPT: usize = 64;

/// The server's answer to a claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    pub entity: EntityId,
    pub granted: bool,
    pub code: u32,
}

pub(crate) fn read(event: &Event) -> Option<Answer> {
    if event.name != PICKUP {
        return None;
    }
    let body = event.args.first()?;
    Some(Answer {
        entity: EntityId::new(body.get("entity")?.as_u64()?)?,
        granted: body.get("granted")?.as_bool()?,
        code: body.get("code").and_then(Value::as_u64).unwrap_or(0) as u32,
    })
}

/// This game's copy of a shared object.
enum Body {
    Loading(u32),
    /// The game's creation task, polled each frame.
    Creating(Creation),
    Live(u128),
    /// A door: the game's own, found by its hash.
    Door,
    Failed,
}

struct Copy {
    body: Body,
    simulating: Option<bool>,
    generation: u32,
    applied: Option<ObjectDetail>,
    /// A door: open past [`OPENED`] when last looked at.
    open: bool,
}

#[derive(Default)]
struct Objects {
    answers: VecDeque<Answer>,
    outgoing: Vec<ToServer>,
    reports: Vec<Report>,
    copies: BTreeMap<EntityId, Copy>,
    /// The pickup claimed and not answered, and when.
    claimed: Option<(EntityId, Instant)>,
    reset: bool,
}

static OBJECTS: LazyLock<Mutex<Objects>> = LazyLock::new(Mutex::default);

/// The session thread's share: the server's answers.
pub(crate) fn orders(events: &[Event]) {
    let Ok(mut objects) = OBJECTS.lock() else {
        return;
    };
    for answer in events.iter().filter_map(read) {
        if objects.answers.len() == KEPT {
            objects.answers.pop_front();
        }
        objects.answers.push_back(answer);
    }
}

/// For the session thread: the claims to send.
pub(crate) fn requests() -> Vec<ToServer> {
    OBJECTS
        .lock()
        .map(|mut objects| std::mem::take(&mut objects.outgoing))
        .unwrap_or_default()
}

/// For the session thread: the state of the props this game simulates.
pub(crate) fn reports() -> Vec<Report> {
    OBJECTS
        .lock()
        .map(|objects| objects.reports.clone())
        .unwrap_or_default()
}

/// The session ended: that server's objects go with the next frame.
pub(crate) fn clear() {
    if let Ok(mut objects) = OBJECTS.lock() {
        objects.answers.clear();
        objects.outgoing.clear();
        objects.reports.clear();
        objects.reset = true;
    }
}

/// This feature's entries in the registry: the copies that are made, with their objects.
fn publish(objects: &Objects) {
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

fn record(decision: u16, id: EntityId, value: f32, code: u32) {
    telemetry::record(Record::Decision {
        decision,
        entity: Entity::Object(id.get()),
        weapon: 0,
        value,
        code,
    });
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// A prop's state as the game has it.
fn state(game: &Game, object: &Value) -> Option<State> {
    let state = State {
        position: game.vector("GET_ENTITY_COORDS", &[object.clone(), json!(true)])?,
        rotation: game
            .vector("GET_ENTITY_ROTATION", &[object.clone(), json!(2)])
            .unwrap_or_default(),
        velocity: game
            .vector("GET_ENTITY_SPEED_VECTOR", &[object.clone(), json!(false)])
            .unwrap_or_default(),
        engine: 0.0,
        body: 0.0,
        flags: 0,
    };
    state.valid().then_some(state)
}

/// The game's door (its 64-bit handle) for a shared one: `model` is the door's
/// model key, and the door is the object of that model nearest `position`. A 32-bit `model` may
/// instead be the game's own hash for a door of the map (`_GET_DOOR_FROM_HASH`).
fn door(game: &Game, model: u64, position: [f32; 3]) -> Option<Value> {
    let found = |door: Option<Vec<Value>>| {
        door?
            .into_iter()
            .next()
            .filter(|door| !door.is_null() && door.as_i64() != Some(0))
    };
    let hash = u32::try_from(model)
        .ok()
        .or_else(|| i32::try_from(model as i64).ok().map(|hash| hash as u32));
    if let Some(door) =
        hash.and_then(|hash| found(game.call("_GET_DOOR_FROM_HASH", &[json!(hash)])))
    {
        return Some(door);
    }
    let object = game.entity(
        "GET_CLOSEST_OBJECT_OF_TYPE",
        &[
            motion::vector(position),
            json!(DOOR_SEARCH),
            json!(model as i64),
            json!(false),
            json!(false),
            json!(false),
        ],
    )?;
    found(game.call("_GET_DOOR_FROM_ENTITY", &[object]))
}

/// Start a prop's copy of `model` (its 64-bit key) at `position`: `VI_CREATE_OBJECT_ASYNC`
/// with the calling program's token for the object task type, as `romevi_game::spawn` makes
/// peds and vehicles (docs/design/NATIVES-TRACED.md). The object is in the task some frames
/// later ([`made`]).
fn create(game: &Game, model: u64, position: [f32; 3]) -> Body {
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
fn made(game: &Game, guid: u128, position: [f32; 3], heading: f32) {
    let object = handle(guid);
    game.run(
        "SET_ENTITY_AS_MISSION_ENTITY",
        &[object.clone(), json!(true), json!(true)],
    );
    motion::put(game, &object, position, heading);
}

/// Apply what the server decided of a copy: frozen, hidden, a door's lock. False when a door is
/// not found yet, or the prop's copy is not made yet (it is tried again).
fn apply(
    game: &Game,
    id: EntityId,
    copy: &Copy,
    model: u64,
    position: [f32; 3],
    detail: &ObjectDetail,
) -> bool {
    let before = copy.applied.as_ref();
    let changed = |flag: u8| before.is_none_or(|b| (b.flags ^ detail.flags) & flag != 0);
    match copy.body {
        Body::Door => {
            if changed(object_flag::LOCKED) {
                let Some(door) = door(game, model, position) else {
                    return false;
                };
                let locked = detail.flags & object_flag::LOCKED != 0;
                game.run("_SET_DOOR_LOCK_STATE", &[door, json!(i32::from(locked))]);
                record(decision::DOOR_STATE, id, if locked { 1.0 } else { 0.0 }, 0);
            }
        }
        Body::Live(guid) => {
            let object = handle(guid);
            if changed(object_flag::FROZEN) {
                let frozen = detail.flags & object_flag::FROZEN != 0;
                game.run("FREEZE_ENTITY_POSITION", &[object.clone(), json!(frozen)]);
            }
            if changed(object_flag::HIDDEN) {
                let shown = detail.flags & object_flag::HIDDEN == 0;
                game.run("SET_ENTITY_VISIBLE", &[object.clone(), json!(shown)]);
                game.run(
                    "SET_ENTITY_COLLISION",
                    &[object, json!(shown), json!(shown), json!(true)],
                );
            }
        }
        Body::Loading(_) | Body::Creating(_) | Body::Failed => return false,
    }
    true
}

/// Once a frame: the copies of the shared objects in `entities`, what this game simulates read
/// back, the server's answers and the local player's claims. `me` is this player's server id.
/// The registry has the copies afterwards.
pub(crate) fn tick(
    game: &Game,
    me: Option<PlayerId>,
    shown: bool,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
) {
    advance(game, me, shown, entities, reading);
    if let Ok(objects) = OBJECTS.lock() {
        publish(&objects);
    }
}

/// The frame's work of [`tick`].
fn advance(
    game: &Game,
    me: Option<PlayerId>,
    shown: bool,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
) {
    let Ok(mut guard) = OBJECTS.lock() else {
        return;
    };
    let objects = &mut *guard;
    if !shown || objects.reset {
        for (_, copy) in std::mem::take(&mut objects.copies) {
            if let Body::Live(guid) = copy.body {
                game.delete(guid);
            }
        }
        objects.reports.clear();
        objects.claimed = None;
        objects.reset = false;
        if !shown {
            return;
        }
    }
    for answer in objects.answers.drain(..).collect::<Vec<_>>() {
        if objects.claimed.is_some_and(|(id, _)| id == answer.entity) {
            objects.claimed = None;
        }
        record(
            if answer.granted {
                decision::PICKUP_GRANTED
            } else {
                decision::PICKUP_REFUSED
            },
            answer.entity,
            0.0,
            answer.code,
        );
    }
    let listed: BTreeSet<EntityId> = entities
        .iter()
        .filter(|e| e.kind == entity::Kind::Object)
        .map(|e| e.id)
        .collect();
    let gone: Vec<EntityId> = objects
        .copies
        .keys()
        .filter(|id| !listed.contains(id))
        .copied()
        .collect();
    for id in gone {
        if let Some(Copy {
            body: Body::Live(guid),
            ..
        }) = objects.copies.remove(&id)
        {
            game.delete(guid);
        }
    }
    let now = Instant::now();
    let mut reports = Vec::new();
    let mut starts = 0;
    for shared in entities.iter().filter(|e| e.kind == entity::Kind::Object) {
        let Some(detail) = shared.detail.object() else {
            continue;
        };
        let copy = objects.copies.entry(shared.id).or_insert_with(|| Copy {
            body: if detail.role == Role::Door {
                Body::Door
            } else {
                Body::Loading(0)
            },
            simulating: None,
            generation: 0,
            applied: None,
            open: false,
        });
        match &mut copy.body {
            Body::Loading(frames) => {
                let key = json!(shared.model as i64);
                game.run("REQUEST_MODEL", &[key.clone(), json!(false)]);
                if game.bool("HAS_MODEL_LOADED", std::slice::from_ref(&key)) {
                    if starts < STARTS_PER_FRAME {
                        starts += 1;
                        copy.body = create(game, shared.model, shared.body.position);
                    }
                } else {
                    *frames += 1;
                    if *frames > LOAD_FRAMES {
                        tracing::debug!("shared object {}: its model did not load", shared.id);
                        copy.body = Body::Failed;
                    }
                }
            }
            Body::Creating(creation) => {
                // SAFETY: as in `create`.
                match unsafe { creation.poll(game.image()) } {
                    Progress::Waiting => {}
                    Progress::Done(guid) => {
                        made(game, guid, shared.body.position, shared.body.heading());
                        copy.body = Body::Live(guid);
                    }
                    Progress::Failed(error) => {
                        tracing::warn!("shared object {} could not be made: {error}", shared.id);
                        copy.body = Body::Failed;
                    }
                }
            }
            Body::Live(_) | Body::Door | Body::Failed => {}
        }
        if copy.applied.as_ref() != Some(detail)
            && apply(
                game,
                shared.id,
                copy,
                shared.model,
                shared.body.position,
                detail,
            )
        {
            copy.applied = Some(*detail);
        }
        match copy.body {
            Body::Live(guid) => {
                let object = handle(guid);
                let simulating = me.is_some() && shared.simulator == me;
                if copy.simulating != Some(simulating) {
                    if copy.simulating.is_some() {
                        record(
                            decision::OBJECT_SIMULATION,
                            shared.id,
                            if simulating { 1.0 } else { 0.0 },
                            0,
                        );
                    }
                    copy.simulating = Some(simulating);
                }
                if simulating {
                    if copy.generation != shared.generation {
                        motion::put(game, &object, shared.body.position, shared.body.heading());
                        copy.generation = shared.generation;
                    }
                    if let Some(state) = state(game, &object)
                        && let Ok(body) = PackedBody::pack(&state)
                    {
                        reports.push(Report {
                            id: shared.id,
                            generation: shared.generation,
                            body,
                        });
                    }
                } else if detail.flags & object_flag::FROZEN == 0
                    || copy.generation != shared.generation
                {
                    copy.generation = shared.generation;
                    motion::put(game, &object, shared.body.position, shared.body.heading());
                    game.run(
                        "SET_ENTITY_ROTATION",
                        &[
                            object,
                            motion::vector(shared.body.rotation),
                            json!(2),
                            json!(true),
                        ],
                    );
                }
            }
            Body::Door => {
                // The player opening a door near them.
                let near = reading
                    .is_some_and(|me| distance(me.position, shared.body.position) <= DOOR_NEAR);
                if near && let Some(door) = door(game, shared.model, shared.body.position) {
                    let open = game
                        .float("_GET_DOOR_OPEN_RATIO", &[door])
                        .is_some_and(|ratio| ratio.abs() > OPENED);
                    if open && !copy.open {
                        telemetry::record(Record::Action {
                            action: act::DOOR,
                            weapon: 0,
                            entity: Entity::Object(shared.id.get()),
                            arg: i32::from(detail.flags & object_flag::LOCKED != 0),
                        });
                    }
                    copy.open = open;
                }
            }
            Body::Loading(_) | Body::Creating(_) | Body::Failed => {}
        }
        // A pickup in reach, on foot and alive: claimed.
        let available = detail.role == Role::Pickup && detail.flags & object_flag::HIDDEN == 0;
        if available
            && let Some(me) = reading
            && me.vehicle.is_none()
            && me.health > 0
            && distance(me.position, shared.body.position) <= REACH
            && objects
                .claimed
                .is_none_or(|(_, at)| now.saturating_duration_since(at) >= CLAIM_AGAIN)
        {
            objects.outgoing.push(ToServer::Take {
                entity: shared.id.get(),
            });
            objects.claimed = Some((shared.id, now));
            telemetry::record(Record::Action {
                action: act::PICKUP,
                weapon: 0,
                entity: Entity::Object(shared.id.get()),
                arg: 0,
            });
        }
    }
    objects.reports = reports;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_s_pickup_answers_are_read_and_nothing_else() {
        let answer = Event::new(
            PICKUP,
            vec![json!({"entity": 1_048_577, "granted": false, "code": 13})],
        )
        .unwrap();
        assert_eq!(
            read(&answer),
            Some(Answer {
                entity: EntityId::new(1_048_577).unwrap(),
                granted: false,
                code: 13
            })
        );
        let player = Event::new(PICKUP, vec![json!({"entity": 3, "granted": true})]).unwrap();
        assert_eq!(read(&player), None, "a player's id is not an object's");
        assert_eq!(
            read(&Event::new("romevi:seat", vec![json!({})]).unwrap()),
            None
        );
    }
}

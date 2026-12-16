// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The objects' frame: the copies made, simulated here or put where the views have them, doors
//! watched and pickups claimed.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use romevi_game::spawn::Progress;
use romevi_session::PlayerId;
use romevi_session::entity::{self, EntityId, PackedBody, Report, Role, object_flag};
use romevi_session::packet::ToServer;
use serde_json::json;

use crate::game::local::Reading;
use crate::game::motion;
use crate::game::{Game, entity as handle};
use crate::telemetry::{self, Entity, Record, act, decision};

use super::copies::{
    Body, Copy, LOAD_FRAMES, OBJECTS, STARTS_PER_FRAME, apply, create, made, publish, record, state,
};
use super::doors::{DOOR_NEAR, OPENED, distance, door};

/// The local player claims a pickup from within this (the server allows a little more).
pub(crate) const REACH: f32 = 1.5;

/// A claim not answered is made again after this.
pub(super) const CLAIM_AGAIN: Duration = Duration::from_secs(2);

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
pub(super) fn advance(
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

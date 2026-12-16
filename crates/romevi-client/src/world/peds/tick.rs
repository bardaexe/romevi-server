// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The peds' frame: the relationship groups, the copies made, simulated here or walked where the
//! views have them, seated, killed and brought back.

use std::collections::BTreeSet;
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{self, EntityId, PackedBody, Report, Task, ped, ped_flag};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use crate::game::{Game, entity as handle, making, motion};
use crate::telemetry::decision;
use crate::world::registry;

use super::copies::{Armed, Copy, PEDS, kill, publish, record, state};
use super::detail::{apply, arm};
use super::tasks::{ended, start};

/// Once a frame: the copies of `entities` (the shared peds and vehicles near this player), what
/// this game simulates read back. `me` is this player's server id; with `shown` false there
/// are none. The registry has the copies afterwards.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>, shown: bool, entities: &[entity::Shared]) {
    advance(game, me, shown, entities);
    if let Ok(peds) = PEDS.lock() {
        publish(&peds);
    }
}

/// The frame's work of [`tick`].
pub(super) fn advance(game: &Game, me: Option<PlayerId>, shown: bool, entities: &[entity::Shared]) {
    let Ok(mut guard) = PEDS.lock() else { return };
    let peds = &mut *guard;
    if !shown || peds.reset {
        for (_, copy) in std::mem::take(&mut peds.copies) {
            if let Some(guid) = copy.body.live() {
                game.delete(guid);
            }
        }
        peds.reports.clear();
        peds.applied_relations = None;
        peds.reset = false;
        if !shown {
            return;
        }
    }
    if peds.relations != peds.applied_relations
        && let Some(relations) = peds.relations.clone()
    {
        let (groups, table) = &relations;
        for group in groups {
            game.run("ADD_RELATIONSHIP_GROUP", &[json!(group)]);
        }
        for (relation, group, other) in table {
            game.run(
                "SET_RELATIONSHIP_BETWEEN_GROUPS",
                &[json!(relation), json!(group), json!(other)],
            );
        }
        peds.applied_relations = Some(relations);
    }
    let listed: BTreeSet<EntityId> = entities
        .iter()
        .filter(|e| e.kind == entity::Kind::Ped)
        .map(|e| e.id)
        .collect();
    let gone: Vec<EntityId> = peds
        .copies
        .keys()
        .filter(|id| !listed.contains(id))
        .copied()
        .collect();
    for id in gone {
        if let Some(copy) = peds.copies.remove(&id)
            && let Some(guid) = copy.body.live()
        {
            game.delete(guid);
        }
    }
    let mut starts = 0;
    let mut gives = 0;
    let mut reports = Vec::new();
    for shared in entities.iter().filter(|e| e.kind == entity::Kind::Ped) {
        let Some(detail) = shared.detail.ped() else {
            continue;
        };
        let copy = peds.copies.entry(shared.id).or_insert_with(|| Copy {
            model: shared.model,
            body: making::Body::Loading {
                model: shared.model,
                frames: 0,
            },
            place: shared.body.position,
            simulating: None,
            generation: 0,
            applied: None,
            task: None,
            dead: false,
            seated: None,
            tasked: None,
            armed: Armed::Unarmed,
        });
        copy.place = shared.body.position;
        if matches!(copy.body, making::Body::Resting(0)) {
            copy.body = making::Body::Loading {
                model: copy.model,
                frames: 0,
            };
        }
        making::step(
            game,
            &mut copy.body,
            shared.body.position,
            shared.body.heading(),
            false,
            &mut starts,
            &|| format!("shared ped {}", shared.id.get()),
        );
        let Some(guid) = copy.body.live() else {
            continue;
        };
        let ped = handle(guid);
        let simulating = me.is_some() && shared.simulator == me;
        if copy.simulating != Some(simulating) {
            game.run(
                "SET_ENTITY_AS_MISSION_ENTITY",
                &[ped.clone(), json!(true), json!(true)],
            );
            // A copy only the server moves does not react to the world on its own, keeps the
            // walk it is given and does not fall over by itself.
            game.run(
                "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS",
                &[ped.clone(), json!(!simulating)],
            );
            game.run("SET_PED_KEEP_TASK", &[ped.clone(), json!(!simulating)]);
            game.run("SET_PED_CAN_RAGDOLL", &[ped.clone(), json!(simulating)]);
            if !simulating && copy.simulating.is_some() {
                // Its task was this game's: the walk takes over.
                game.run(
                    "CLEAR_PED_TASKS",
                    &[ped.clone(), json!(false), json!(false)],
                );
            }
            copy.tasked = None;
            if copy.simulating.is_some() {
                record(
                    decision::PED_SIMULATION,
                    shared.id,
                    if simulating { 1.0 } else { 0.0 },
                    0,
                );
            }
            copy.simulating = Some(simulating);
            copy.applied = None;
            copy.task = None;
        }
        if copy.applied.as_ref() != Some(detail) {
            apply(game, &ped, detail, copy.applied.as_ref(), simulating);
            copy.applied = Some(detail.clone());
        }
        arm(game, guid, detail.weapon, &mut copy.armed, &mut gives);
        let dead = shared.body.flags & ped::DEAD != 0;
        // Its seat, as the server has it: a copy is put there; a simulated ped gets in by its
        // task, or is put there when no task takes it.
        let seat = entity::Shared::seat_of_ped(entities, shared.id)
            .and_then(|(vehicle, seat)| Some((registry::vehicle(vehicle)?, seat)));
        let entering = matches!(detail.task, Task::EnterVehicle { .. })
            && detail.flags & ped_flag::TASK_ENDED == 0;
        if seat != copy.seated && !dead && (!simulating || !entering) {
            if let Some((car, seat)) = seat {
                game.run(
                    "SET_PED_INTO_VEHICLE",
                    &[ped.clone(), handle(car), json!(seat)],
                );
            }
            copy.seated = seat;
        }
        if simulating {
            if copy.generation != shared.generation {
                if copy.seated.is_none() {
                    motion::put(game, &ped, shared.body.position, shared.body.heading());
                }
                if !dead {
                    game.run(
                        "SET_ENTITY_HEALTH",
                        &[
                            ped.clone(),
                            json!(shared.body.engine.round() as i64),
                            Value::Null,
                            json!(false),
                            json!(false),
                        ],
                    );
                    game.run(
                        "SET_PED_ARMOUR",
                        &[ped.clone(), json!(shared.body.body.round() as i64)],
                    );
                }
                copy.generation = shared.generation;
            }
            if dead && !copy.dead {
                copy.dead = true;
                romevi_game::hooks::ordered(|| kill(game, &ped, &Value::Null));
            }
            let state = state(game, &ped, &shared.body);
            // The task: each new number once; its end told once.
            if !dead && detail.flags & ped_flag::TASK_ENDED == 0 {
                let number = detail.task_number;
                match copy.task {
                    Some((started, since, told)) if started == number => {
                        let at = state.as_ref().map_or(shared.body.position, |s| s.position);
                        if !told && ended(game, &ped, &detail.task, since, at) {
                            peds.outgoing.push(ToServer::TaskEnded {
                                entity: shared.id.get(),
                                number,
                            });
                            copy.task = Some((started, since, true));
                        }
                    }
                    _ => {
                        if start(game, me, guid, &detail.task) {
                            copy.task = Some((number, Instant::now(), false));
                            record(
                                decision::PED_TASK,
                                shared.id,
                                f32::from(number),
                                u32::from(detail.task.code()),
                            );
                        }
                    }
                }
            }
            if let Some(state) = state
                && let Ok(body) = PackedBody::pack(&state)
            {
                reports.push(Report {
                    id: shared.id,
                    generation: shared.generation,
                    body,
                });
            }
        } else {
            copy.generation = shared.generation;
            if copy.seated.is_none() {
                // It walks where the views have it, as a player's stand-in does: animated, not
                // put there each frame; a dead or frozen one, or one far from it, is put there.
                let frozen = detail.flags & ped_flag::FROZEN != 0;
                let pose = motion::pose_of(
                    shared.body.position,
                    shared.body.heading(),
                    shared.body.velocity,
                );
                match pose.filter(|_| !dead && !frozen) {
                    Some(pose) => {
                        motion::walk(game, &ped, &mut copy.tasked, &pose);
                    }
                    None => {
                        motion::put(game, &ped, shared.body.position, shared.body.heading());
                        copy.tasked = None;
                    }
                }
            }
            if dead && !copy.dead {
                copy.dead = true;
                romevi_game::hooks::ordered(|| kill(game, &ped, &Value::Null));
            }
        }
        if !dead && copy.dead {
            // A resource brought it back to life: a new copy.
            copy.dead = false;
            game.delete(guid);
            copy.body = making::Body::Loading {
                model: copy.model,
                frames: 0,
            };
            copy.applied = None;
            copy.task = None;
            copy.seated = None;
            copy.tasked = None;
        }
    }
    peds.reports = reports;
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The objects' frame: the copies made, simulated here or put where the views have them, doors
//! watched and pickups claimed.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_game::script::events;
use romevi_game::spawn::Progress;
use romevi_session::PlayerId;
use romevi_session::entity::{
    self, EntityId, ObjectDetail, PackedBody, Report, Role, Take, object_flag,
};
use romevi_session::packet::ToServer;

use crate::game::local::Reading;
use crate::game::model_hold::ModelHold;
use crate::game::native;
use crate::game::{Game, angles, entity as handle, motion, take_up};
use crate::platform::telemetry::{self, Entity, Record, act, decision};

use super::copies::{
    Body, Copy, LOAD_FRAMES, OBJECTS, Objects, STARTS_PER_FRAME, apply, create, made, publish,
    record, state,
};
use super::doors::{DOOR_NEAR, GameDoors, OPENED, distance, door};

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

/// The frame's work of [`tick`], in its steps, the map's broken and looted objects last.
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
        drop_copies(game, objects);
        if !shown {
            return;
        }
    }
    super::copies::own_again(game, objects);
    answered(objects);
    drop_gone(game, objects, entities);
    let now = Instant::now();
    let mut reports = Vec::new();
    let mut starts = 0;
    for shared in entities.iter().filter(|e| e.kind == entity::Kind::Object) {
        let Some(detail) = shared.detail.object() else {
            continue;
        };
        let copy = copy_of(&mut objects.copies, shared, detail);
        make(game, copy, shared, &mut starts);
        // What an event's script made is the script's to freeze and hide, as long as it runs.
        copy.scripted &= shared.event;
        // Held in place too while it waits for a game to simulate it.
        let mut shown = *detail;
        if crate::world::registry::waits(shared) {
            shown.flags |= object_flag::FROZEN;
        }
        if !copy.scripted && copy.applied.as_ref() != Some(&shown) && apply(game, copy, &shown) {
            copy.applied = Some(shown);
        }
        match copy.body {
            Body::Live(guid) => {
                simulate_or_follow(game, copy, guid, me, shared, detail, &mut reports);
            }
            Body::Door => {
                move_door(game, copy, shared, detail, now);
                watch_door(game, copy, shared, detail, reading);
            }
            Body::Loading(..) | Body::Creating(..) | Body::Failed => {}
        }
        claim(objects, shared, detail, reading, now);
    }
    objects.reports = reports;
    drop(guard);
    // The map's own objects near the player: the step's end, so the frame's order stays.
    crate::world::map_objects::tick(game, reading);
}

/// Every copy goes: the session ended, or the player is not in the server's world.
pub(super) fn drop_copies(game: &Game, objects: &mut Objects) {
    for (_, copy) in std::mem::take(&mut objects.copies) {
        if !copy.scripted {
            give_up(game, copy);
        }
    }
    objects.reports.clear();
    objects.claimed = None;
    objects.reset = false;
}

/// The server's answers to claims: the claim answered is done, and each is recorded.
fn answered(objects: &mut Objects) {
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
}

/// Copies of what left this game's view go.
fn drop_gone(game: &Game, objects: &mut Objects, entities: &[entity::Shared]) {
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
        if let Some(copy) = objects.copies.remove(&id)
            && !(copy.scripted && events::hosted().is_some())
        {
            give_up(game, copy);
        }
    }
}

/// The copy of `shared`, a new one when there is none: a door is the game's own, a prop's model
/// loads first.
pub(super) fn copy_of<'a>(
    copies: &'a mut BTreeMap<EntityId, Copy>,
    shared: &entity::Shared,
    detail: &ObjectDetail,
) -> &'a mut Copy {
    copies.entry(shared.id).or_insert_with(|| Copy {
        body: if detail.role == Role::Door {
            Body::Door
        } else {
            Body::Loading(0, ModelHold::new(shared.model))
        },
        simulating: None,
        generation: 0,
        applied: None,
        open: false,
        door: Default::default(),
        scripted: false,
    })
}

/// A prop's copy on its way: its model loaded, its creation started (a few a frame) and polled.
fn make(game: &Game, copy: &mut Copy, shared: &entity::Shared, starts: &mut usize) {
    match &mut copy.body {
        Body::Loading(frames, hold) => {
            // A streamed model whose files are not live yet is not asked of the game.
            if crate::assets::waiting(shared.model) {
                return;
            }
            if hold.request(game) {
                if *starts < STARTS_PER_FRAME {
                    *starts += 1;
                    // The hold goes on into the creation; the model is let go once it is done.
                    let hold = hold.take();
                    copy.body = create(game, shared.model, shared.body.position, hold);
                }
            } else {
                *frames += 1;
                if *frames > LOAD_FRAMES {
                    tracing::debug!("shared object {}: its model did not load", shared.id);
                    copy.body = Body::Failed;
                }
            }
        }
        Body::Creating(creation, _) => {
            // SAFETY: as in `create`.
            match unsafe { creation.poll(game.image()) } {
                Progress::Waiting => {}
                Progress::Done(guid) => {
                    made(
                        game,
                        guid,
                        shared.body.position,
                        shared.body.heading().to_radians(),
                    );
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
}

/// A prop's copy that is made: this game's to move, a new generation put once and its state
/// read back for the report; any other put where the views have it, a frozen one only once a
/// generation.
fn simulate_or_follow(
    game: &Game,
    copy: &mut Copy,
    guid: u128,
    me: Option<PlayerId>,
    shared: &entity::Shared,
    detail: &ObjectDetail,
    reports: &mut Vec<Report>,
) {
    if crate::world::registry::entity_fastened(shared.id) {
        return;
    }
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
        // The script's own is where it is when the server takes it.
        if copy.scripted && copy.generation == 0 {
            copy.generation = shared.generation;
        }
        if copy.generation != shared.generation {
            // Only what the server changed, its pitch and roll included; all of it for a copy
            // new to this game.
            let take = if copy.generation == 0 {
                Take::ALL
            } else {
                shared.take
            };
            take_up::place(game, &object, &shared.body, take);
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
    } else if detail.flags & object_flag::FROZEN == 0 || copy.generation != shared.generation {
        copy.generation = shared.generation;
        motion::put(
            game,
            &object,
            shared.body.position,
            shared.body.heading().to_radians(),
        );
        angles::turn(game, &object, shared.body.rotation);
    }
}

/// The server's lock and hold on a door.
fn move_door(
    game: &Game,
    copy: &mut Copy,
    shared: &entity::Shared,
    detail: &ObjectDetail,
    now: Instant,
) {
    let mut doors = GameDoors {
        game,
        model: shared.model,
        position: shared.body.position,
    };
    if let Some(locked) = copy.door.step(&mut doors, detail, now) {
        let value = if locked { 1.0 } else { 0.0 };
        record(decision::DOOR_STATE, shared.id, value, 0);
    }
}

/// A copy leaves this game: a prop goes, a door is the game's own again.
fn give_up(game: &Game, copy: Copy) {
    match copy.body {
        Body::Live(guid) => game.delete(guid),
        Body::Door => copy.door.give_back(&mut GameDoors {
            game,
            // Never looked for again: what the door already has is enough.
            model: 0,
            position: [0.0; 3],
        }),
        Body::Loading(..) | Body::Creating(..) | Body::Failed => {}
    }
}

/// The player opening a door near them.
fn watch_door(
    game: &Game,
    copy: &mut Copy,
    shared: &entity::Shared,
    detail: &ObjectDetail,
    reading: Option<&Reading>,
) {
    let near = reading.is_some_and(|me| distance(me.position, shared.body.position) <= DOOR_NEAR);
    if near && let Some(door) = door(game, shared.model, shared.body.position) {
        let open = game
            .float(native!("_GET_DOOR_OPEN_RATIO"), &[door])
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

/// A pickup in reach, on foot and alive: claimed.
fn claim(
    objects: &mut Objects,
    shared: &entity::Shared,
    detail: &ObjectDetail,
    reading: Option<&Reading>,
    now: Instant,
) {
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

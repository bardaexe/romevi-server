// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The peds' frame: the relationship groups, the copies made, simulated here or walked where the
//! views have them, seated, killed and brought back.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{
    self, Body as State, EntityId, PackedBody, PedDetail, Report, Task, ped, ped_flag,
};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use romevi_game::script::events;

use crate::game::arming::{Armed, arm};
use crate::game::native;
use crate::game::settling::Settling;
use crate::game::{Game, entity as handle, making, motion};
use crate::platform::telemetry::decision;
use crate::world::registry;

use super::copies::{Copy, PEDS, Peds, kill, publish, record, state};
use super::detail::apply;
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

/// What a frame's copies share: the creations and the weapons given this frame, and the reports
/// of the copies this game simulates.
#[derive(Default)]
struct Round {
    starts: usize,
    gives: usize,
    reports: Vec<Report>,
}

/// One shared ped as the views have it this frame, with its copy's ped in this game.
struct Shown<'a> {
    shared: &'a entity::Shared,
    detail: &'a PedDetail,
    guid: u128,
    ped: Value,
    /// This game simulates it.
    simulating: bool,
    dead: bool,
    /// Its ped may have its health written (`crate::game::settling`): not on the frame it was
    /// bound.
    settled: bool,
}

/// The frame's work of [`tick`], in its steps.
fn advance(game: &Game, me: Option<PlayerId>, shown: bool, entities: &[entity::Shared]) {
    let Ok(mut guard) = PEDS.lock() else { return };
    let peds = &mut *guard;
    if !shown || peds.reset {
        drop_copies(game, peds);
        if !shown {
            return;
        }
    }
    relate(game, peds);
    drop_gone(game, peds, entities);
    let mut round = Round::default();
    for shared in entities.iter().filter(|e| e.kind == entity::Kind::Ped) {
        let Some(detail) = shared.detail.ped() else {
            continue;
        };
        show(game, peds, me, entities, shared, detail, &mut round);
    }
    peds.reports = round.reports;
}

/// Every copy goes: the session ended, or the player is not in the server's world. What an
/// event's script moves is the script's to remove.
fn drop_copies(game: &Game, peds: &mut Peds) {
    for (_, copy) in std::mem::take(&mut peds.copies) {
        if let Some(guid) = copy.body.live().filter(|_| !copy.scripted) {
            game.delete(guid);
        }
    }
    peds.reports.clear();
    peds.lost.clear();
    peds.applied_relations = None;
    peds.reset = false;
}

/// The server's relationship groups and table, applied once each time they change.
fn relate(game: &Game, peds: &mut Peds) {
    if peds.relations != peds.applied_relations
        && let Some(relations) = peds.relations.clone()
    {
        let (groups, table) = &relations;
        for group in groups {
            game.run(native!("ADD_RELATIONSHIP_GROUP"), &[json!(group)]);
        }
        for (relation, group, other) in table {
            game.run(
                native!("SET_RELATIONSHIP_BETWEEN_GROUPS"),
                &[json!(relation), json!(group), json!(other)],
            );
        }
        peds.applied_relations = Some(relations);
    }
}

/// Copies of what left this game's view go.
fn drop_gone(game: &Game, peds: &mut Peds, entities: &[entity::Shared]) {
    let listed: BTreeSet<EntityId> = entities
        .iter()
        .filter(|e| e.kind == entity::Kind::Ped)
        .map(|e| e.id)
        .collect();
    peds.lost.retain(|id, _| listed.contains(id));
    let gone: Vec<EntityId> = peds
        .copies
        .keys()
        .filter(|id| !listed.contains(id))
        .copied()
        .collect();
    for id in gone {
        if let Some(copy) = peds.copies.remove(&id)
            && let Some(guid) = copy.body.live()
            && !(copy.scripted && events::hosted().is_some())
        {
            game.delete(guid);
        }
    }
}

/// One shared ped's copy this frame: made, handed over, dressed and armed, seated, simulated
/// here or walked where the views have it, and made again when a resource brought it back.
fn show(
    game: &Game,
    peds: &mut Peds,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
    shared: &entity::Shared,
    detail: &PedDetail,
    round: &mut Round,
) {
    let copy = copy_of(&mut peds.copies, shared);
    let simulating = me.is_some() && shared.simulator == me;
    let shown = (shared.id, shared.generation, simulating);
    // Gone from the game: made again next frame, and the server told when this game simulated
    // it.
    if making::lost(game, &copy.body, shown, &mut peds.lost, &mut peds.outgoing) {
        peds.copies.remove(&shared.id);
        return;
    }
    making::step(
        game,
        &mut copy.body,
        shared.body.position,
        shared.body.heading(),
        false,
        &mut round.starts,
        &|| format!("shared ped {}", shared.id.get()),
    );
    let Some(guid) = copy.body.live() else {
        return;
    };
    if own_script(copy, shared, simulating) {
        return report_scripted(game, copy, (shared, detail, guid), &mut round.reports);
    }
    let this = Shown {
        shared,
        detail,
        guid,
        ped: handle(guid),
        simulating,
        dead: shared.body.flags & ped::DEAD != 0,
        // `making::lost` found it in the game this frame.
        settled: copy.settling.due(guid, Instant::now(), true),
    };
    hand_over(game, copy, &this);
    if super::skins::dress_copy(shared.id.get(), guid, copy.model, &mut copy.worn) {
        return remake(game, peds, shared.id, guid);
    }
    if copy.applied.as_ref() != Some(detail) {
        apply(
            game,
            &this.ped,
            detail,
            copy.applied.as_ref(),
            this.simulating,
        );
        copy.applied = Some(detail.clone());
    }
    arm(game, guid, detail.weapon, &mut copy.armed, &mut round.gives);
    seat(game, copy, entities, &this);
    if this.simulating {
        let outgoing = &mut peds.outgoing;
        ride_along(game, outgoing, copy, entities, &this);
        simulate(game, outgoing, copy, me, &this, &mut round.reports);
    } else {
        walk_copy(game, copy, &this);
    }
    revive(game, copy, &this);
}

/// A copy this game simulates that rides with a player: seated where the server says, and out
/// of a vehicle it left it follows its player on foot again (its task starts again).
fn ride_along(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    copy: &mut Copy,
    entities: &[entity::Shared],
    this: &Shown,
) {
    let ped = (this.shared.id, &this.ped);
    let task = &this.detail.task;
    if super::riding::step(game, outgoing, &mut copy.riding, entities, ped, task) {
        copy.task = None;
    }
}

/// A copy whose skin was taken away goes: it is made again, in its model's own look, next frame.
fn remake(game: &Game, peds: &mut Peds, id: EntityId, guid: u128) {
    game.delete(guid);
    peds.copies.remove(&id);
}

/// The copy of `shared`, made a new one (its model loading) when there is none or it rests.
pub(super) fn copy_of<'a>(
    copies: &'a mut BTreeMap<EntityId, Copy>,
    shared: &entity::Shared,
) -> &'a mut Copy {
    let copy = copies.entry(shared.id).or_insert_with(|| Copy {
        model: shared.model,
        body: making::Body::Loading {
            model: shared.model,
            frames: 0,
        },
        place: shared.body.position,
        simulating: None,
        generation: 0,
        heal_due: false,
        settling: Settling::default(),
        applied: None,
        task: None,
        dead: false,
        seated: None,
        tasked: None,
        armed: Armed::Unarmed,
        scripted: false,
        riding: Default::default(),
        worn: None,
    });
    copy.place = shared.body.position;
    if matches!(copy.body, making::Body::Resting(0)) {
        copy.body = making::Body::Loading {
            model: copy.model,
            frames: 0,
        };
    }
    copy
}

/// Whether the script of the street event this game hosts moves the copy now. Once the event is
/// over, the copy is this game's to simulate like any other from where it stands: it is taken
/// over, not put anywhere.
fn own_script(copy: &mut Copy, shared: &entity::Shared, simulating: bool) -> bool {
    if copy.scripted && !shared.event {
        copy.scripted = false;
        copy.simulating = None;
    }
    copy.scripted && simulating
}

/// One the script of the event this game hosts moves: it is only read for the report, killed when
/// the server says it died, and put somewhere only when a resource moved it (a later generation
/// than the one it was taken in).
fn report_scripted(
    game: &Game,
    copy: &mut Copy,
    (shared, detail, guid): (&entity::Shared, &PedDetail, u128),
    reports: &mut Vec<Report>,
) {
    let this = Shown {
        shared,
        detail,
        guid,
        ped: handle(guid),
        simulating: true,
        dead: shared.body.flags & ped::DEAD != 0,
        settled: copy.settling.due(guid, Instant::now(), true),
    };
    copy.simulating = Some(true);
    if copy.generation == 0 {
        copy.generation = shared.generation;
    }
    take_up(game, copy, &this);
    let mut state = state(game, &this.ped, &shared.body);
    keep_health(copy, shared, state.as_mut());
    report(shared, state, reports);
}

/// Who simulates the copy changed: this game's own to move, or one only the server moves.
fn hand_over(game: &Game, copy: &mut Copy, this: &Shown) {
    let (ped, simulating) = (&this.ped, this.simulating);
    if copy.simulating != Some(simulating) {
        game.run(
            native!("SET_ENTITY_AS_MISSION_ENTITY"),
            &[ped.clone(), json!(true), json!(true)],
        );
        // A copy only the server moves does not react to the world on its own, keeps the
        // walk it is given and does not fall over by itself.
        game.run(
            native!("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS"),
            &[ped.clone(), json!(!simulating)],
        );
        game.run(
            native!("SET_PED_KEEP_TASK"),
            &[ped.clone(), json!(!simulating)],
        );
        game.run(
            native!("SET_PED_CAN_RAGDOLL"),
            &[ped.clone(), json!(simulating)],
        );
        if !simulating && copy.simulating.is_some() {
            // Its task was this game's: the walk takes over.
            game.run(
                native!("CLEAR_PED_TASKS"),
                &[ped.clone(), json!(false), json!(false)],
            );
        }
        copy.tasked = None;
        if copy.simulating.is_some() {
            record(
                decision::PED_SIMULATION,
                this.shared.id,
                if simulating { 1.0 } else { 0.0 },
                0,
            );
        }
        copy.simulating = Some(simulating);
        copy.applied = None;
        copy.task = None;
    }
}

/// Its seat, as the server has it: a copy is put there; a simulated ped gets in by its task, or
/// is put there when no task takes it.
fn seat(game: &Game, copy: &mut Copy, entities: &[entity::Shared], this: &Shown) {
    let (ped, detail, simulating, dead) = (&this.ped, this.detail, this.simulating, this.dead);
    let seat = entity::Shared::seat_of_ped(entities, this.shared.id)
        .and_then(|(vehicle, seat)| Some((registry::vehicle(vehicle)?, seat)));
    // A simulated ped getting in, or riding along, walks into its seat (`tasks`, `riding`).
    let entering = matches!(detail.task, Task::EnterVehicle { .. } | Task::Ride { .. })
        && detail.flags & ped_flag::TASK_ENDED == 0;
    if seat != copy.seated && !dead && (!simulating || !entering) {
        if let Some((car, seat)) = seat {
            game.run(
                native!("SET_PED_INTO_VEHICLE"),
                &[ped.clone(), handle(car), json!(seat)],
            );
        }
        copy.seated = seat;
    }
}

/// A copy this game simulates: a new generation taken up, its task followed, its state read back
/// for the report.
fn simulate(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    copy: &mut Copy,
    me: Option<PlayerId>,
    this: &Shown,
    reports: &mut Vec<Report>,
) {
    take_up(game, copy, this);
    let mut state = state(game, &this.ped, &this.shared.body);
    keep_health(copy, this.shared, state.as_mut());
    follow_task(game, outgoing, copy, me, this, state.as_ref());
    report(this.shared, state, reports);
}

/// A new generation put and healed once (healed once its ped may be written to), its death
/// shown.
fn take_up(game: &Game, copy: &mut Copy, this: &Shown) {
    let (shared, ped, dead) = (this.shared, &this.ped, this.dead);
    if copy.generation != shared.generation {
        if copy.seated.is_none() {
            motion::put(game, ped, shared.body.position, shared.body.heading());
        }
        copy.heal_due = !dead;
        copy.generation = shared.generation;
    }
    if copy.heal_due && (dead || this.settled) {
        copy.heal_due = false;
        if !dead {
            game.run(
                native!("SET_ENTITY_HEALTH"),
                &[
                    ped.clone(),
                    json!(shared.body.engine.round() as i64),
                    Value::Null,
                    json!(false),
                    json!(false),
                ],
            );
            game.run(
                native!("SET_PED_ARMOUR"),
                &[ped.clone(), json!(shared.body.body.round() as i64)],
            );
        }
    }
    if dead && !copy.dead && this.settled {
        copy.dead = true;
        romevi_game::hooks::ordered(|| kill(game, ped, &Value::Null));
    }
}

/// Not healed yet: the health the game shows is not the server's.
fn keep_health(copy: &Copy, shared: &entity::Shared, state: Option<&mut State>) {
    if copy.heal_due
        && let Some(read) = state
    {
        read.engine = shared.body.engine;
    }
}

fn report(shared: &entity::Shared, state: Option<State>, reports: &mut Vec<Report>) {
    if let Some(state) = state
        && let Ok(body) = PackedBody::pack(&state)
    {
        reports.push(Report {
            id: shared.id,
            generation: shared.generation,
            body,
        });
    }
}

/// The task: each new number once; its end told once.
fn follow_task(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    copy: &mut Copy,
    me: Option<PlayerId>,
    this: &Shown,
    state: Option<&State>,
) {
    let (shared, detail, ped) = (this.shared, this.detail, &this.ped);
    if !this.dead && detail.flags & ped_flag::TASK_ENDED == 0 {
        let number = detail.task_number;
        match copy.task {
            Some((started, since, told)) if started == number => {
                let at = state.map_or(shared.body.position, |s| s.position);
                if !told && ended(game, ped, &detail.task, since, at) {
                    outgoing.push(ToServer::TaskEnded {
                        entity: shared.id.get(),
                        number,
                    });
                    copy.task = Some((started, since, true));
                }
            }
            _ => {
                if start(game, me, this.guid, &detail.task) {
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
}

/// A copy another game simulates walks where the views have it, as a player's stand-in does:
/// animated, not put there each frame; a dead or frozen one, or one far from it, is put there.
/// Each new generation gives it the server's armour.
fn walk_copy(game: &Game, copy: &mut Copy, this: &Shown) {
    let (shared, ped, dead) = (this.shared, &this.ped, this.dead);
    if copy.generation != shared.generation && !dead {
        // The server's armour on this copy too, as on the simulating game's.
        game.run(
            native!("SET_PED_ARMOUR"),
            &[ped.clone(), json!(shared.body.body.round() as i64)],
        );
    }
    copy.generation = shared.generation;
    if copy.seated.is_none() {
        let frozen = this.detail.flags & ped_flag::FROZEN != 0;
        let pose = motion::pose_of(
            shared.body.position,
            shared.body.heading(),
            shared.body.velocity,
        );
        match pose.filter(|_| !dead && !frozen) {
            Some(pose) => {
                motion::walk(game, ped, &mut copy.tasked, &pose);
            }
            None => {
                motion::put(game, ped, shared.body.position, shared.body.heading());
                copy.tasked = None;
            }
        }
    }
    if dead && !copy.dead && this.settled {
        copy.dead = true;
        romevi_game::hooks::ordered(|| kill(game, ped, &Value::Null));
    }
}

/// A resource brought it back to life: a new copy.
fn revive(game: &Game, copy: &mut Copy, this: &Shown) {
    if !this.dead && copy.dead {
        copy.dead = false;
        game.delete(this.guid);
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

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The peds' frame: the relationship groups, the copies made, simulated here or walked where the
//! views have them, seated, killed and brought back.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::entity::{
    self, Body as State, EntityId, PackedBody, PedDetail, Report, Take, Task, ped, ped_flag, take,
};
use romevi_session::packet::ToServer;
use serde_json::{Value, json};

use crate::game::arming::{Armed, arm};
use crate::game::native;
use crate::game::settling::Settling;
use crate::game::{Game, entity as handle, making, motion, take_up};
use crate::platform::telemetry::decision;
use crate::world::registry;

use super::copies::{Copy, PEDS, Peds, kill, publish, record, state};
use super::detail::{apply, fight_style};
use super::falls::{self, Able, Step};
use super::falls_game::{Live, supported};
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
    /// It is down or getting up from a fall (`falls`): nothing else moves, seats or holds it.
    falling: bool,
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
    super::orders::tell_support(peds, supported(game));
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

/// Every copy goes: the session ended, or the player is not in the server's world.
pub(super) fn drop_copies(game: &Game, peds: &mut Peds) {
    for (_, copy) in std::mem::take(&mut peds.copies) {
        if let Some(guid) = copy.body.live() {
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
    let mut this = Shown {
        shared,
        detail,
        guid,
        ped: handle(guid),
        simulating,
        dead: shared.body.flags & ped::DEAD != 0,
        // `making::lost` found it in the game this frame.
        settled: copy.settling.due(guid, Instant::now(), true),
        falling: copy.fall.active(),
    };
    hand_over(game, copy, &this);
    if super::skins::dress_copy(shared.id.get(), guid, copy.model, &mut copy.worn) {
        return remake(game, peds, shared.id, guid);
    }
    this.falling = fall(game, copy, &this);
    apply_detail(game, copy, &this);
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

/// Its fall on a resource's request: whether it is down or getting up. Once it is up its task
/// starts again where this game simulates it, and a copy another game simulates is told where
/// to walk again.
fn fall(game: &Game, copy: &mut Copy, this: &Shown) -> bool {
    let able = Able {
        dead: this.dead,
        seated: copy.seated.is_some(),
    };
    let mut body = Live {
        game,
        ped: &this.ped,
        simulating: this.simulating,
        frozen: this.detail.flags & ped_flag::FROZEN != 0,
    };
    let asked = (this.detail.fall, this.detail.fall_ms);
    if falls::step(&mut copy.fall, asked, able, &mut body, Instant::now()) == Step::Rose {
        copy.task = None;
        copy.tasked = None;
    }
    copy.fall.active()
}

/// What the server decided of the copy, applied when it changed, and its fight style; while it
/// is down both wait until it is up.
fn apply_detail(game: &Game, copy: &mut Copy, this: &Shown) {
    if this.falling {
        return;
    }
    let detail = this.detail;
    if copy.applied.as_ref() != Some(detail) {
        let before = copy.applied.as_ref();
        apply(game, &this.ped, detail, before, this.simulating);
        copy.applied = Some(detail.clone());
    }
    fight_style(game, &this.ped, &mut copy.fight_style, detail.fight_style);
}

/// A copy this game simulates that rides with a player: seated where the server says, and out
/// of a vehicle it left it follows its player on foot again (its task starts again). Not while
/// it is down.
fn ride_along(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    copy: &mut Copy,
    entities: &[entity::Shared],
    this: &Shown,
) {
    if this.falling {
        return;
    }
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
fn copy_of<'a>(copies: &'a mut BTreeMap<EntityId, Copy>, shared: &entity::Shared) -> &'a mut Copy {
    let copy = copies.entry(shared.id).or_insert_with(|| Copy {
        model: shared.model,
        body: making::Body::Loading {
            model: shared.model,
            frames: 0,
        },
        place: shared.body.position,
        simulating: None,
        generation: 0,
        heal: Take::NONE,
        settling: Settling::default(),
        applied: None,
        task: None,
        dead: false,
        seated: None,
        tasked: None,
        armed: Armed::Unarmed,
        riding: Default::default(),
        worn: None,
        fall: Default::default(),
        fight_style: 0,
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
        // Never on a ped that is down: its fall holds it again once it is up.
        if !copy.fall.active() {
            game.run(
                native!("SET_PED_CAN_RAGDOLL"),
                &[ped.clone(), json!(simulating)],
            );
        }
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
/// is put there when no task takes it. Not while it is down.
fn seat(game: &Game, copy: &mut Copy, entities: &[entity::Shared], this: &Shown) {
    if this.falling {
        return;
    }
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

/// A copy this game simulates: a new generation put and healed once (healed once its ped may be
/// written to), its death shown, its task followed, its state read back for the report.
fn simulate(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    copy: &mut Copy,
    me: Option<PlayerId>,
    this: &Shown,
    reports: &mut Vec<Report>,
) {
    let (shared, ped, dead) = (this.shared, &this.ped, this.dead);
    if copy.generation != shared.generation {
        // Only what the server changed (all of it for a copy new to this game); a ped stays
        // upright, and walks on as this game moves it.
        let take = if copy.generation == 0 {
            Take::ALL
        } else {
            shared.take
        };
        if copy.seated.is_none() {
            let placed = Take::parts(take.parts & (take::POSITION | take::HEADING));
            take_up::place(game, ped, &shared.body, placed);
        }
        // Waits with what an earlier generation still has to set.
        let health = take.parts & (take::ENGINE_HEALTH | take::BODY_HEALTH);
        copy.heal = copy.heal.with(Take::parts(health));
        copy.generation = shared.generation;
    }
    if copy.heal != Take::NONE && (dead || this.settled) {
        let take = std::mem::take(&mut copy.heal);
        if !dead {
            take_health(game, ped, &shared.body, take);
        }
    }
    if dead && !copy.dead && this.settled {
        copy.dead = true;
        romevi_game::hooks::ordered(|| kill(game, ped, &Value::Null));
    }
    let mut state = state(game, ped, &shared.body);
    if copy.heal.has(take::ENGINE_HEALTH)
        && let Some(read) = state.as_mut()
    {
        // Not healed yet: the health the game shows is not the server's.
        read.engine = shared.body.engine;
    }
    follow_task(game, outgoing, copy, me, this, state.as_ref());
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

/// A ped's health and armour, as far as `take` names them.
fn take_health(game: &Game, ped: &Value, body: &State, take: Take) {
    if take.has(take::ENGINE_HEALTH) {
        game.run(
            native!("SET_ENTITY_HEALTH"),
            &[
                ped.clone(),
                json!(body.engine.round() as i64),
                Value::Null,
                json!(false),
                json!(false),
            ],
        );
    }
    if take.has(take::BODY_HEALTH) {
        game.run(
            native!("SET_PED_ARMOUR"),
            &[ped.clone(), json!(body.body.round() as i64)],
        );
    }
}

/// The task: each new number once; its end told once. Not while it is down: a limp ped would
/// read as a task that ended.
fn follow_task(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    copy: &mut Copy,
    me: Option<PlayerId>,
    this: &Shown,
    state: Option<&State>,
) {
    let (shared, detail, ped) = (this.shared, this.detail, &this.ped);
    if !this.dead && !this.falling && detail.flags & ped_flag::TASK_ENDED == 0 {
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
/// Each new generation gives it the server's armour. While it is down it is neither walked nor
/// put.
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
    if copy.seated.is_none() && !this.falling {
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
        // A new ped in the game: no fall to finish, no style given yet.
        copy.fall = Default::default();
        copy.fight_style = 0;
    }
}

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
use crate::game::{Game, entity as handle, limp, making, motion, take_up};
use crate::platform::telemetry::decision;
use crate::world::registry;

use super::copies::{Copy, PEDS, Peds, kill, publish, record, state};
use super::detail::apply;
use super::records::{self, Now};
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
    // Gone from the game: made again next frame; the server is told when this game simulated it.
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
    nobody_else(&mut copy.body, shared);
    let Some(guid) = copy.body.live() else {
        return;
    };
    let this = Shown {
        shared,
        detail,
        guid,
        ped: handle(guid),
        simulating,
        dead: shared.body.flags & ped::DEAD != 0,
        settled: copy.settling.due(guid, Instant::now(), true),
    };
    match usable(game, copy, entities, &this) {
        Now::Write => {}
        Now::Leave => return,
        Now::Remake => return remake(game, peds, shared.id, guid),
    }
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
}

/// One of the streets whose model does not load waits for it: they are not made as the story's
/// player, or a street would be full of that one person.
fn nobody_else(body: &mut making::Body, shared: &entity::Shared) {
    let fallback = matches!(body, making::Body::Loading { model, .. }
        if *model == making::FALLBACK_MODEL);
    if shared.street && fallback && shared.model != making::FALLBACK_MODEL {
        *body = making::Body::Resting(making::RETRY_FRAMES);
    }
}

/// Whoever is in the game is drawn (`super::seen`), before anything may leave them alone. Whether the
/// copy is of no use.
fn draw(game: &Game, copy: &mut Copy, entities: &[entity::Shared], this: &Shown) -> bool {
    let rides = !this.simulating && !this.dead;
    let ped = (this.shared, this.guid);
    super::seen::step(game, &mut copy.seen, ped, entities, rides)
}

/// A copy the game never seated goes, and is made anew after a rest.
fn rest(game: &Game, copy: &mut Copy, guid: u128) {
    game.delete(guid);
    copy.body = making::Body::Resting(making::RETRY_FRAMES);
    copy.seen = Default::default();
    copy.falls = Default::default();
    copy.simulating = None;
    copy.generation = 0;
    copy.applied = None;
    copy.task = None;
    copy.seated = None;
    copy.tasked = None;
    copy.armed = Armed::Unarmed;
}

/// The copy's ped is drawn, and whether it can be written to (`super::records`); said once when it
/// cannot. One the game never seated rests; one that was brought back to life is made again: a new
/// ped takes up all the server has of it.
fn usable(game: &Game, copy: &mut Copy, entities: &[entity::Shared], this: &Shown) -> Now {
    let rises = copy.rising.due(copy.dead && !this.dead, Instant::now());
    if copy.dead && !this.dead {
        return if rises { Now::Remake } else { Now::Leave };
    }
    if draw(game, copy, entities, this) {
        let id = this.shared.id.get();
        tracing::info!(
            "shared ped {id}: the game does not seat it in its vehicle; made anew later"
        );
        rest(game, copy, this.guid);
        return Now::Leave;
    }
    let max_health = i64::from(this.detail.max_health);
    let whole = records::whole(game, this.guid, &this.ped, max_health);
    if !whole && copy.bare.is_none() {
        tracing::info!(
            "shared ped {}: the game keeps no health record for it and makes none now; left alone",
            this.shared.id.get()
        );
    }
    records::now(whole, &mut copy.bare, Instant::now())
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

/// A copy whose skin was taken away, or that was brought back to life, goes: it is made again,
/// in its model's own look and with all the server has of it, next frame.
fn remake(game: &Game, peds: &mut Peds, id: EntityId, guid: u128) {
    game.delete(guid);
    peds.copies.remove(&id);
}

/// The copy of `shared`, made a new one (its model loading) when there is none or it rests.
fn copy_of<'a>(copies: &'a mut BTreeMap<EntityId, Copy>, shared: &entity::Shared) -> &'a mut Copy {
    let copy = copies.entry(shared.id).or_insert_with(|| Copy {
        model: shared.model,
        body: making::Body::loading(shared.model),
        place: shared.body.position,
        simulating: None,
        generation: 0,
        heal: Take::NONE,
        settling: Settling::default(),
        bare: None,
        applied: None,
        task: None,
        dead: false,
        rising: Default::default(),
        seated: None,
        tasked: None,
        armed: Armed::Unarmed,
        riding: Default::default(),
        worn: None,
        falls: Default::default(),
        seen: Default::default(),
    });
    copy.place = shared.body.position;
    if matches!(copy.body, making::Body::Resting(0)) {
        copy.body = making::Body::loading(copy.model);
    }
    copy
}

/// Who simulates the copy changed: this game's own to move, or one only the server moves. A
/// copy handed away while the game has it limp keeps its ragdoll and its task until it is up
/// ([`motion::limp`]): the hand-over is tried again each frame.
fn hand_over(game: &Game, copy: &mut Copy, this: &Shown) {
    let (ped, simulating) = (&this.ped, this.simulating);
    if copy.simulating != Some(simulating) {
        if !simulating && motion::limp(game, ped) {
            return;
        }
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
        limp::hold_on(game, ped, !simulating);
        copy.falls = Default::default();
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
/// is put there when no task takes it. A limp ped is seated once it is up ([`motion::limp`]).
fn seat(game: &Game, copy: &mut Copy, entities: &[entity::Shared], this: &Shown) {
    let (ped, detail, simulating, dead) = (&this.ped, this.detail, this.simulating, this.dead);
    let seat = entity::Shared::seat_of_ped(entities, this.shared.id)
        .and_then(|(vehicle, seat)| Some((registry::vehicle(vehicle)?, seat)));
    // A simulated ped getting in, or riding along, walks into its seat (`tasks`, `riding`).
    let entering = matches!(detail.task, Task::EnterVehicle { .. } | Task::Ride { .. })
        && detail.flags & ped_flag::TASK_ENDED == 0;
    if seat != copy.seated && !dead && (!simulating || !entering) {
        if let Some((car, seat)) = seat {
            if motion::limp(game, ped) {
                return;
            }
            game.run(
                native!("SET_PED_INTO_VEHICLE"),
                &[ped.clone(), handle(car), json!(seat)],
            );
        } else if !simulating && !motion::limp(game, ped) {
            super::falls::out(game, ped);
            copy.tasked = None;
        }
        copy.seated = seat;
    }
}

/// A copy this game simulates: a new generation put and healed once (healed once its ped may be
/// written to), its death shown, its task followed, its state read back for the report. One that
/// moves a limp ped is taken up once the ped is up ([`waits`]), and reported as the generation
/// before until then, which the server drops.
fn simulate(
    game: &Game,
    outgoing: &mut Vec<ToServer>,
    copy: &mut Copy,
    me: Option<PlayerId>,
    this: &Shown,
    reports: &mut Vec<Report>,
) {
    let (shared, ped, dead) = (this.shared, &this.ped, this.dead);
    // Only what the server changed (all of it for a copy new to this game); a ped stays
    // upright, and walks on as this game moves it.
    let take = if copy.generation == 0 {
        Take::ALL
    } else {
        shared.take
    };
    let placed = Take::parts(take.parts & (take::POSITION | take::HEADING));
    let moves = copy.seated.is_none() && placed != Take::NONE;
    if copy.generation != shared.generation && !waits(moves, dead, || motion::limp(game, ped)) {
        if moves {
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
    if let Some(read) = state.as_mut() {
        read.flags |= super::falls::told(game, &mut copy.falls, ped, copy.seated);
    }
    follow_task(game, outgoing, copy, me, this, state.as_ref());
    if let Some(state) = state
        && let Ok(body) = PackedBody::pack(&state)
    {
        reports.push(Report {
            id: shared.id,
            generation: copy.generation,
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
                if keeps_riding(shared.street, copy.seated.is_some(), &detail.task)
                    || start(game, me, this.guid, &detail.task)
                {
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
/// One the game has limp is left where it lies ([`motion::limp`]): it gets up by itself, and one
/// that is dead is put only when it lies far from its place (a resource moved it). Each new
/// generation gives it the server's armour.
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
    let down = copy.seated.is_none()
        && super::falls::follow(game, &mut copy.falls, ped, shared.body.flags);
    if copy.seated.is_none() && !down && !lies(game, this) {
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

/// Whether someone of the streets in a vehicle is left to what they do there: the server has them
/// standing, and told to stand a driver would stop the car the streets have just sent on its way.
fn keeps_riding(street: bool, seated: bool, task: &Task) -> bool {
    street && seated && matches!(task, Task::Stand)
}

/// Whether a new generation is not taken up yet: one that `moves` a living ped the game has
/// limp. A dead one never gets up, so it is not waited for.
fn waits(moves: bool, dead: bool, limp: impl FnOnce() -> bool) -> bool {
    moves && !dead && limp()
}

/// Whether a copy another game simulates is left where it lies: limp, and not a dead one far
/// from where the server has it.
fn lies(game: &Game, this: &Shown) -> bool {
    motion::limp(game, &this.ped) && !(this.dead && far(game, this))
}

/// Whether the copy is as far from the server's place as a standing one may be before it is put.
fn far(game: &Game, this: &Shown) -> bool {
    let arguments = [this.ped.clone(), json!(true)];
    let wanted = this.shared.body.position;
    game.vector(native!("GET_ENTITY_COORDS"), &arguments)
        .is_some_and(|at| {
            let off: [f32; 3] = std::array::from_fn(|axis| at[axis] - wanted[axis]);
            off[0].hypot(off[1]).hypot(off[2]) > motion::snap_distance([0.0; 3])
        })
}

#[cfg(test)]
mod tests {
    use super::{keeps_riding, waits};
    use romevi_session::entity::Task;

    #[test]
    fn a_street_driver_taken_over_is_not_told_to_stand() {
        assert!(keeps_riding(true, true, &Task::Stand));
        assert!(!keeps_riding(true, false, &Task::Stand), "on foot");
        assert!(!keeps_riding(false, true, &Task::Stand), "a resource's");
        assert!(!keeps_riding(true, true, &Task::Wander));
    }

    #[test]
    fn only_a_living_limp_ped_that_would_be_moved_waits() {
        assert!(waits(true, false, || true));
        assert!(!waits(true, false, || false), "on its feet");
        let asked = || -> bool { panic!("the game is not asked") };
        assert!(!waits(true, true, asked), "a dead one never gets up");
        assert!(
            !waits(false, false, asked),
            "healed or armoured where it lies"
        );
    }
}

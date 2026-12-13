//! Shared peds, this game's side (phase 4). Resources create them on the server
//! (`romevi-server` `npcs.rs`); the server decides who simulates each; this game shows, and for
//! the ones it simulates runs their tasks and reports.
//!
//! - **Copies.** Every shared ped the server's views list gets a copy here, made with the
//!   game's own ped creation. A copy this game does not simulate moves like a player's stand-in
//!   (`others::walk`): it walks, runs or sprints toward where the views have it (interpolated),
//!   with the gait its speed gives, and is put there only when far from it, dead or frozen. It
//!   cannot be hurt here (invincible, and with the hooks a stand-in of the policy); it dies when
//!   the server says so.
//! - **Simulation.** A ped this game simulates is the game's to move: it takes up the server's
//!   state on each new generation (place, health, armour), runs the task the server's detail
//!   names (each new task number once), says when a task that ends has ended (`ped.task`),
//!   and reports position, heading, speed, health and death with each sync. Its fights with
//!   players and shared peds go through the hooks' policy as claims (`crate::hits`).
//! - **Detail.** Weapon, relationship group, maximum health, invincibility and freezing are the
//!   server's word, applied to every copy.
//! - **Relationship groups.** The server's table (`romevi:relationships`) is applied with
//!   `ADD_RELATIONSHIP_GROUP` for each group, then `SET_RELATIONSHIP_BETWEEN_GROUPS`; every
//!   game puts other players' stand-ins in the game's `PLAYER` group.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{
    self, Body as State, EntityId, PackedBody, PedDetail, Report, Task, ped, ped_flag,
};
use romevi_session::packet::ToServer;
use romevi_session::resource::Event;
use serde_json::{Value, json};

use crate::natives::{Game, entity as handle};
use crate::others::{self, Body};
use crate::telemetry::{self, Entity, Record, decision};

const RELATIONSHIPS: &str = "romevi:relationships";
/// A go-to task has ended within this of its point.
const ARRIVED: f32 = 1.5;
/// A task is not checked for its end before it has run this long.
const SETTLE: Duration = Duration::from_millis(500);
/// `TASK_GO_TO_COORD_ANY_MEANS`'s script task, as `GET_SCRIPT_TASK_STATUS` names it.
const GO_TO_TASK: i32 = 0x51;
/// `GET_SCRIPT_TASK_STATUS`: the ped is not running that script task.
const NO_TASK: i64 = 7;

/// The server's relationship table: its groups' hashes, and `(relation, group, other)`.
type Relations = (Vec<u32>, Vec<(u8, u32, u32)>);

/// This game's copy of a shared ped.
struct Copy {
    model: u64,
    body: Body,
    simulating: Option<bool>,
    generation: u32,
    /// The detail last applied.
    applied: Option<PedDetail>,
    /// The task number started here, when, and whether its end was told.
    task: Option<(u16, Instant, bool)>,
    /// Shown dead here.
    dead: bool,
    /// The vehicle copy and seat it was put in.
    seated: Option<(u128, i8)>,
    /// A copy another game simulates: when it was last told where to walk.
    tasked: Option<Instant>,
}

#[derive(Default)]
struct Peds {
    outgoing: Vec<ToServer>,
    reports: Vec<Report>,
    copies: BTreeMap<EntityId, Copy>,
    relations: Option<Relations>,
    applied_relations: Option<Relations>,
    reset: bool,
}

static PEDS: LazyLock<Mutex<Peds>> = LazyLock::new(Mutex::default);

/// The server's relationship table, from its event.
pub(crate) fn read_relations(event: &Event) -> Option<Relations> {
    if event.name != RELATIONSHIPS {
        return None;
    }
    let body = event.args.first()?;
    let relations = body.get("relations")?.as_array()?;
    let mut groups: Vec<u32> = body
        .get("groups")
        .and_then(Value::as_object)
        .map(|groups| groups.keys().filter_map(|hash| hash.parse().ok()).collect())
        .unwrap_or_default();
    groups.sort_unstable();
    groups.dedup();
    Some((
        groups,
        relations
            .iter()
            .filter_map(|row| {
                let row = row.as_array()?;
                let number = |i: usize| row.get(i)?.as_u64();
                Some((
                    u8::try_from(number(0)?).ok()?,
                    u32::try_from(number(1)?).ok()?,
                    u32::try_from(number(2)?).ok()?,
                ))
            })
            .collect(),
    ))
}

/// The session thread's share: the server's relationship table.
pub(crate) fn orders(events: &[Event]) {
    let Some(relations) = events.iter().rev().find_map(read_relations) else {
        return;
    };
    if let Ok(mut peds) = PEDS.lock() {
        peds.relations = Some(relations);
    }
}

/// For the session thread: the tasks that ended here.
pub(crate) fn requests() -> Vec<ToServer> {
    PEDS.lock()
        .map(|mut peds| std::mem::take(&mut peds.outgoing))
        .unwrap_or_default()
}

/// For the session thread: the state of the peds this game simulates, as last read.
pub(crate) fn reports() -> Vec<Report> {
    PEDS.lock()
        .map(|peds| peds.reports.clone())
        .unwrap_or_default()
}

/// The session ended: that server's peds go with the next frame.
pub(crate) fn clear() {
    if let Ok(mut peds) = PEDS.lock() {
        peds.outgoing.clear();
        peds.reports.clear();
        peds.relations = None;
        peds.reset = true;
    }
}

/// This game's ped for a shared one, if it has its copy.
pub(crate) fn local(id: EntityId) -> Option<u128> {
    PEDS.lock().ok()?.copies.get(&id)?.body.live()
}

/// Every copy: the shared ped, this game's ped, and whether this game simulates it.
pub(crate) fn copies() -> Vec<(EntityId, u128, bool)> {
    PEDS.lock().map_or_else(
        |_| Vec::new(),
        |peds| {
            peds.copies
                .iter()
                .filter_map(|(id, copy)| {
                    Some((*id, copy.body.live()?, copy.simulating == Some(true)))
                })
                .collect()
        },
    )
}

/// A server damage order for ped `id`: its health here, and at 0 its death (run inside
/// `hooks::ordered`, by `crate::fight`).
pub(crate) fn damaged(game: &Game, id: EntityId, health: f32, dead: bool, killer: &Value) {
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
    } else if copy.simulating == Some(true) {
        game.run(
            "SET_ENTITY_HEALTH",
            &[
                ped,
                json!(health.round() as i64),
                killer.clone(),
                json!(false),
                json!(false),
            ],
        );
    }
}

fn kill(game: &Game, ped: &Value, killer: &Value) {
    game.run("SET_ENTITY_INVINCIBLE", &[ped.clone(), json!(false)]);
    game.run(
        "SET_ENTITY_HEALTH",
        &[
            ped.clone(),
            json!(0),
            killer.clone(),
            json!(false),
            json!(false),
        ],
    );
}

fn record(decision: u16, id: EntityId, value: f32, code: u32) {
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
fn state(game: &Game, ped: &Value, server: &State) -> Option<State> {
    let position = game.vector("GET_ENTITY_COORDS", &[ped.clone(), json!(true)])?;
    let heading = game
        .float("GET_ENTITY_HEADING", std::slice::from_ref(ped))
        .unwrap_or(0.0);
    let velocity = game
        .vector("GET_ENTITY_SPEED_VECTOR", &[ped.clone(), json!(false)])
        .unwrap_or_default();
    let health = game
        .int("GET_ENTITY_HEALTH", std::slice::from_ref(ped))
        .map_or(server.engine, |h| h as f32)
        .clamp(0.0, ped::MAX_HEALTH);
    let mut flags = server.flags & ped::DEAD;
    if health <= 0.0 || game.bool("IS_PED_DEAD_OR_DYING", &[ped.clone(), json!(true)]) {
        flags |= ped::DEAD;
    }
    let state = State {
        position,
        rotation: [0.0, 0.0, heading],
        velocity,
        engine: health,
        body: server.body,
        flags,
    };
    state.valid().then_some(state)
}

/// The game's entity for a task's target: a player (the local one or a stand-in), a shared ped
/// or a shared vehicle.
fn target(game: &Game, me: Option<PlayerId>, id: u64) -> Option<Value> {
    match EntityId::new(id) {
        Some(entity) => local(entity)
            .or_else(|| crate::vehicles::local(entity))
            .map(handle),
        None if Some(PlayerId::new(id)) == me => game.ped(),
        None => others::stand_in(PlayerId::new(id)).map(handle),
    }
}

/// Start `task` on `ped`; whether it could start now (a target out of reach waits).
fn start(game: &Game, me: Option<PlayerId>, ped: &Value, task: &Task) -> bool {
    let ped = ped.clone();
    match task {
        Task::Stand => {
            game.run(
                "CLEAR_PED_TASKS",
                &[ped.clone(), json!(false), json!(false)],
            );
            game.run("TASK_STAND_STILL", &[ped, json!(-1)])
        }
        Task::Wander => game.run("TASK_WANDER_STANDARD", &[ped, json!(10.0), json!(10)]),
        Task::GoTo { to, speed } => game.run(
            "TASK_GO_TO_COORD_ANY_MEANS",
            &[
                ped,
                others::vector(to.map(f32::from_bits)),
                json!(f32::from(*speed) / 100.0),
                Value::Null,
                json!(false),
                json!(0),
                json!(-1.0),
            ],
        ),
        Task::Follow {
            target: id,
            offset,
            speed,
        } => {
            let Some(other) = target(game, me, *id) else {
                return false;
            };
            game.run(
                "TASK_FOLLOW_TO_OFFSET_OF_ENTITY",
                &[
                    ped,
                    other,
                    others::vector(offset.map(|o| f32::from(o) / 100.0)),
                    json!(f32::from(*speed) / 100.0),
                    json!(-1),
                    json!(1.0),
                    json!(true),
                    json!(false),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            )
        }
        Task::EnterVehicle { vehicle, seat } => {
            let Some(car) = crate::vehicles::local(*vehicle) else {
                return false;
            };
            game.run(
                "TASK_ENTER_VEHICLE",
                &[
                    ped,
                    handle(car),
                    json!(20_000),
                    json!(seat),
                    json!(1.0),
                    json!(1),
                ],
            )
        }
        Task::LeaveVehicle { vehicle } => {
            let Some(car) = crate::vehicles::local(*vehicle) else {
                return false;
            };
            game.run(
                "TASK_LEAVE_VEHICLE",
                &[ped, handle(car), json!(0), json!(0), json!(0), json!(0)],
            )
        }
        // This build has no TASK_PLAY_ANIM: its one animation task is
        // `PLAY_ENTITY_SCRIPTED_ANIM`, which takes a struct not mapped yet
        // (docs/design/NATIVES-TRACED.md). The task is told ended at once (`ended`).
        Task::Animation { .. } => true,
        Task::Combat { target: id } => {
            let Some(other) = target(game, me, *id) else {
                return false;
            };
            game.run(
                "TASK_COMBAT_PED",
                &[ped, other, json!(0), json!(16), json!(0), json!(0)],
            )
        }
    }
}

/// Whether `task`, started `since`, has ended on `ped`. Standing, wandering, following and
/// fighting go on until another task.
fn ended(game: &Game, ped: &Value, task: &Task, since: Instant, at: [f32; 3]) -> bool {
    match task {
        // Not played in this build (`start`): ended at once.
        Task::Animation { .. } => true,
        _ if since.elapsed() < SETTLE => false,
        Task::GoTo { to, .. } => {
            let to = to.map(f32::from_bits);
            let d: f32 = (0..3).map(|i| (to[i] - at[i]).powi(2)).sum::<f32>().sqrt();
            // Or the game no longer runs it (given up, or taken over).
            d <= ARRIVED
                || game.int("GET_SCRIPT_TASK_STATUS", &[ped.clone(), json!(GO_TO_TASK)])
                    == Some(NO_TASK)
        }
        Task::EnterVehicle { vehicle, .. } => crate::vehicles::local(*vehicle).is_some_and(|car| {
            game.bool(
                "IS_PED_IN_VEHICLE",
                &[
                    ped.clone(),
                    handle(car),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            )
        }),
        Task::LeaveVehicle { .. } => !game.bool(
            "IS_PED_IN_ANY_VEHICLE",
            &[ped.clone(), json!(false), json!(false), json!(false)],
        ),
        Task::Stand | Task::Wander | Task::Follow { .. } | Task::Combat { .. } => false,
    }
}

/// Apply what the server decided of a copy (weapon, group, health's maximum, flags).
fn apply(
    game: &Game,
    ped: &Value,
    detail: &PedDetail,
    before: Option<&PedDetail>,
    simulating: bool,
) {
    if before.is_none_or(|b| b.max_health != detail.max_health) {
        game.run(
            "SET_PED_MAX_HEALTH",
            &[ped.clone(), json!(detail.max_health)],
        );
    }
    if detail.group != 0 && before.is_none_or(|b| b.group != detail.group) {
        // A group the game does not have yet takes nobody: it is added first (it adds or
        // finds, so a group already there is kept).
        game.run("ADD_RELATIONSHIP_GROUP", &[json!(detail.group)]);
        game.run(
            "SET_PED_RELATIONSHIP_GROUP_HASH",
            &[ped.clone(), json!(detail.group)],
        );
    }
    if detail.weapon != 0 && before.is_none_or(|b| b.weapon != detail.weapon) {
        // This build gives a weapon only by a script task (`VI_GIVE_ITEM_TO_PED_ASYNC`, with a
        // task-type token, docs/design/NATIVES-TRACED.md), which `romevi_game::spawn` does not
        // run yet: the one the ped holds is selected if it has it.
        game.run(
            "SET_CURRENT_PED_WEAPON",
            &[
                ped.clone(),
                json!(detail.weapon),
                json!(true),
                json!(0),
                json!(false),
                json!(false),
                json!(0),
            ],
        );
    }
    let frozen = detail.flags & ped_flag::FROZEN != 0;
    if before.is_none_or(|b| (b.flags & ped_flag::FROZEN != 0) != frozen) {
        game.run("FREEZE_ENTITY_POSITION", &[ped.clone(), json!(frozen)]);
    }
    // A copy this game does not simulate is never hurt here; a simulated one as the server
    // says (its hits are claims all the same).
    let invincible = !simulating || detail.flags & ped_flag::INVINCIBLE != 0;
    game.run("SET_ENTITY_INVINCIBLE", &[ped.clone(), json!(invincible)]);
}

/// Once a frame: the copies of `entities` (the shared peds and vehicles near this player), what
/// this game simulates read back. `me` is this player's server id; with `shown` false there
/// are none.
pub(crate) fn tick(game: &Game, me: Option<PlayerId>, shown: bool, entities: &[entity::Shared]) {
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
    let mut reports = Vec::new();
    for shared in entities.iter().filter(|e| e.kind == entity::Kind::Ped) {
        let Some(detail) = shared.detail.ped() else {
            continue;
        };
        let copy = peds.copies.entry(shared.id).or_insert_with(|| Copy {
            model: shared.model,
            body: Body::Loading {
                model: shared.model,
                frames: 0,
            },
            simulating: None,
            generation: 0,
            applied: None,
            task: None,
            dead: false,
            seated: None,
            tasked: None,
        });
        if matches!(copy.body, Body::Resting(0)) {
            copy.body = Body::Loading {
                model: copy.model,
                frames: 0,
            };
        }
        others::step(
            game,
            &mut copy.body,
            shared.body.position,
            shared.body.heading(),
            false,
            &mut starts,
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
        let dead = shared.body.flags & ped::DEAD != 0;
        // Its seat, as the server has it: a copy is put there; a simulated ped gets in by its
        // task, or is put there when no task takes it.
        let seat = entity::Shared::seat_of_ped(entities, shared.id)
            .and_then(|(vehicle, seat)| Some((crate::vehicles::local(vehicle)?, seat)));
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
                    others::put(game, &ped, shared.body.position, shared.body.heading());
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
                        if start(game, me, &ped, &detail.task) {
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
                let pose = others::pose_of(
                    shared.body.position,
                    shared.body.heading(),
                    shared.body.velocity,
                );
                match pose.filter(|_| !dead && !frozen) {
                    Some(pose) => others::walk(game, &ped, &mut copy.tasked, &pose),
                    None => {
                        others::put(game, &ped, shared.body.position, shared.body.heading());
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
            copy.body = Body::Loading {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_relationship_table_is_read_and_nothing_else() {
        let event = Event::new(
            RELATIONSHIPS,
            vec![json!({"groups": {"1": "GUARDS"}, "relations": [[5, 1, 2], [0, 1, 1], ["x"]]})],
        )
        .unwrap();
        assert_eq!(
            read_relations(&event),
            Some((vec![1], vec![(5, 1, 2), (0, 1, 1)]))
        );
        let other = Event::new("romevi:damage", vec![json!({})]).unwrap();
        assert_eq!(read_relations(&other), None);
    }
}

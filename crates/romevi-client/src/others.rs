// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The other players in this game: one stand-in ped each, made and removed as the server's views
//! list them (players near this one), moved toward where their own game put them.
//!
//! A stand-in is the framework's: a mission entity that ignores the world's events, keeps its
//! task, does not ragdoll and cannot be hurt by this game (`SET_ENTITY_INVINCIBLE`). Damage
//! reaches it only through the server's orders. Positions come interpolated
//! ([`romevi_session::remote`]); near its target a stand-in walks there with the gait its player
//! has, far from it (or in a vehicle) it is put there.
//!
//! Vehicles: a stand-in whose player sits in a shared vehicle (phase 2) sits in this game's copy
//! of it ([`crate::vehicles`]). In a vehicle that is not shared (one the server refused, or
//! while a proposal is pending) a stand-in that drives gets a private copy of its vehicle, put
//! where the driver's game has it each frame; one that rides along sits in the copy of a driver
//! within [`PASSENGER_REACH`], or stands at its seat's place when there is none.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::spawn::{Creation, Progress};
use romevi_session::{Action, DRIVER, Gait, PlayerId, Transform, action};
use serde_json::{Value, json};

use crate::natives::{Game, entity};

/// The story player's model: the stand-in of a player whose model did not load.
pub(crate) const FALLBACK_MODEL: u64 = 0x6B13_B6B4_3F95_9856;
/// Farther than this from where it should be, a stand-in is put there.
pub(crate) const SNAP_DISTANCE: f32 = 3.0;
/// How often a walking stand-in is given a new task.
pub(crate) const TASK_EVERY: Duration = Duration::from_millis(250);
/// How far ahead (along their velocity) a walking stand-in is sent.
const LEAD: f32 = 0.25;
/// A passenger sits in a driver's copy whose vehicle is this near its own seat.
pub(crate) const PASSENGER_REACH: f32 = 3.0;
/// Frames a model may take to load before the fallback is used.
const LOAD_FRAMES: u32 = 300;
/// Frames before a failed creation is tried again.
const RETRY_FRAMES: u32 = 300;
/// Creations started in one frame.
const STARTS_PER_FRAME: usize = 1;

/// What a stand-in is told this frame.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Move {
    /// Put there at once.
    Snap { at: [f32; 3], heading: f32 },
    /// Walk (run, sprint) there.
    Walk {
        to: [f32; 3],
        speed: f32,
        heading: f32,
    },
    /// Walk there aiming at a point.
    Aim { to: [f32; 3], at: [f32; 3] },
    /// Stand and face this way.
    Face { heading: f32 },
    /// Keep the task it has.
    Hold,
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// What a stand-in on foot at `current` is told to follow `target`; `since` is how long ago it
/// was last given a task.
pub(crate) fn plan(current: [f32; 3], target: &Transform, since: Option<Duration>) -> Move {
    let at = target.position();
    let heading = target.heading().to_degrees();
    if distance(current, at) > SNAP_DISTANCE {
        return Move::Snap { at, heading };
    }
    if since.is_some_and(|since| since < TASK_EVERY) {
        return Move::Hold;
    }
    let motion = target.action();
    let velocity = motion.velocity;
    let to = [
        at[0] + velocity[0] * LEAD,
        at[1] + velocity[1] * LEAD,
        at[2] + velocity[2] * LEAD,
    ];
    if motion.has(action::AIMING)
        && let Some(aim) = target.combat().and_then(|combat| combat.aim)
    {
        return Move::Aim { to, at: aim };
    }
    let speed = match motion.gait {
        Gait::Still if distance(current, at) < 0.5 => return Move::Face { heading },
        Gait::Still | Gait::Walk => 1.0,
        Gait::Run => 2.0,
        Gait::Sprint => 3.0,
    };
    Move::Walk { to, speed, heading }
}

/// An entity being made, or made.
pub(crate) enum Body {
    Loading {
        model: u64,
        frames: u32,
    },
    Creating(Creation),
    Live(u128),
    /// Failed; tried again after these frames.
    Resting(u32),
}

impl Body {
    pub(crate) fn live(&self) -> Option<u128> {
        match self {
            Self::Live(guid) => Some(*guid),
            _ => None,
        }
    }
}

struct StandIn {
    model: u64,
    ped: Body,
    /// The copy of the vehicle this stand-in drives.
    car: Option<(u64, Body)>,
    tasked: Option<Instant>,
    jumping: bool,
    /// The vehicle and seat it was put in.
    seated: Option<(u128, i8)>,
    /// Made the framework's own ([`own`]).
    owned: bool,
    /// Shown dead, on the server's order or its player's state.
    dead: bool,
}

static STAND_INS: Mutex<BTreeMap<PlayerId, StandIn>> = Mutex::new(BTreeMap::new());

/// A player's stand-in, if it is made.
pub(crate) fn stand_in(player: PlayerId) -> Option<u128> {
    STAND_INS.lock().ok()?.get(&player)?.ped.live()
}

/// Every stand-in that is made, with its player.
pub(crate) fn live() -> Vec<(PlayerId, u128)> {
    STAND_INS.lock().map_or_else(
        |_| Vec::new(),
        |stand_ins| {
            stand_ins
                .iter()
                .filter_map(|(player, stand_in)| Some((*player, stand_in.ped.live()?)))
                .collect()
        },
    )
}

/// The server says `player` died: their stand-in dies in this game (`killer`: the killer's
/// stand-in, or null).
pub(crate) fn kill(game: &Game, player: PlayerId, killer: &Value) {
    let Ok(mut stand_ins) = STAND_INS.lock() else {
        return;
    };
    if let Some(stand_in) = stand_ins.get_mut(&player) {
        die(game, stand_in, killer);
    }
}

fn die(game: &Game, stand_in: &mut StandIn, killer: &Value) {
    let Some(guid) = stand_in.ped.live() else {
        return;
    };
    if stand_in.dead {
        return;
    }
    stand_in.dead = true;
    let ped = entity(guid);
    game.run("SET_ENTITY_INVINCIBLE", &[ped.clone(), json!(false)]);
    game.run(
        "SET_ENTITY_HEALTH",
        &[ped, json!(0), killer.clone(), json!(false), json!(false)],
    );
}

fn remove(game: &Game, stand_in: StandIn) {
    if let Some(guid) = stand_in.ped.live() {
        game.delete(guid);
    }
    if let Some(guid) = stand_in.car.and_then(|(_, car)| car.live()) {
        game.delete(guid);
    }
}

/// What has been said in the log of a body's making, so each is said once per entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Told {
    Started,
    Unloaded,
    Failed,
    Live,
}

/// The entities whose making was told, and what of it. Bounded: when full it starts over (a
/// line may then be said again).
static TOLD: Mutex<BTreeSet<(String, Told)>> = Mutex::new(BTreeSet::new());
const TOLD_KEPT: usize = 8192;

/// Whether `told` of `what` is to be said now: the first time only.
pub(crate) fn first(what: &str, told: Told) -> bool {
    let Ok(mut said) = TOLD.lock() else {
        return false;
    };
    if said.len() >= TOLD_KEPT {
        said.clear();
    }
    said.insert((what.to_owned(), told))
}

/// Step a body: load its model, create it, see it done. `starts` counts this frame's
/// creations. `vehicle` makes a vehicle instead of a ped. `what` names it in the log (`shared
/// ped 70001`, `stand-in of player 3`): when its making starts, when its model has not loaded
/// after the wait, when it fails and when it is there, each once.
pub(crate) fn step(
    game: &Game,
    body: &mut Body,
    at: [f32; 3],
    heading: f32,
    vehicle: bool,
    starts: &mut usize,
    what: &dyn Fn() -> String,
) {
    let tell = |told: Told| {
        let what = what();
        first(&what, told).then_some(what)
    };
    match body {
        Body::Loading { model, frames } => {
            let key = json!(*model as i64);
            game.run("REQUEST_MODEL", &[key.clone(), json!(false)]);
            if game.bool("HAS_MODEL_LOADED", &[key]) {
                if *starts >= STARTS_PER_FRAME {
                    return;
                }
                *starts += 1;
                if let Some(what) = tell(Told::Started) {
                    tracing::info!(
                        "{what}: making it (model {model:016X}) at [{:.1}, {:.1}, {:.1}]",
                        at[0],
                        at[1],
                        at[2]
                    );
                }
                // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
                let started = unsafe {
                    if vehicle {
                        Creation::vehicle(game.image(), *model, at, heading)
                    } else {
                        Creation::ped(game.image(), *model, at, heading)
                    }
                };
                *body = match started {
                    Ok(creation) => Body::Creating(creation),
                    Err(error) => {
                        failed(&tell, &error);
                        Body::Resting(RETRY_FRAMES)
                    }
                };
            } else {
                *frames += 1;
                if *frames > LOAD_FRAMES && *model != FALLBACK_MODEL && !vehicle {
                    if let Some(what) = tell(Told::Unloaded) {
                        tracing::info!(
                            "{what}: model {model:016X} did not load in {LOAD_FRAMES} frames; \
                             the story player's is used instead"
                        );
                    }
                    *body = Body::Loading {
                        model: FALLBACK_MODEL,
                        frames: 0,
                    };
                } else if *frames > LOAD_FRAMES {
                    if let Some(what) = tell(Told::Unloaded) {
                        tracing::info!(
                            "{what}: model {model:016X} did not load in {LOAD_FRAMES} frames; \
                             asked again in {RETRY_FRAMES} frames"
                        );
                    }
                    *body = Body::Resting(RETRY_FRAMES);
                }
            }
        }
        Body::Creating(creation) => {
            // SAFETY: as above.
            match unsafe { creation.poll(game.image()) } {
                Progress::Waiting => {}
                Progress::Done(guid) => {
                    if let Some(what) = tell(Told::Live) {
                        tracing::info!("{what}: it is in the game ({guid:032X})");
                    }
                    *body = Body::Live(guid);
                }
                Progress::Failed(error) => {
                    failed(&tell, &error);
                    *body = Body::Resting(RETRY_FRAMES);
                }
            }
        }
        Body::Resting(frames) => {
            *frames = frames.saturating_sub(1);
            if *frames == 0 {
                // The model is asked for again by the caller.
                *body = Body::Resting(0);
            }
        }
        Body::Live(_) => {}
    }
}

/// A making failed: said as a warning the first time for this entity, then tried again.
fn failed(tell: &dyn Fn(Told) -> Option<String>, error: &romevi_game::spawn::Failed) {
    if let Some(what) = tell(Told::Failed) {
        tracing::warn!(
            "{what} could not be made: {error}; tried again every {RETRY_FRAMES} frames"
        );
    }
}

/// Make a stand-in the framework's own, out of the game's hands.
fn own(game: &Game, ped: &Value) {
    game.run(
        "SET_ENTITY_AS_MISSION_ENTITY",
        &[ped.clone(), json!(true), json!(true)],
    );
    game.run(
        "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS",
        &[ped.clone(), json!(true)],
    );
    game.run("SET_PED_KEEP_TASK", &[ped.clone(), json!(true)]);
    game.run("SET_PED_CAN_RAGDOLL", &[ped.clone(), json!(false)]);
    game.run("SET_ENTITY_INVINCIBLE", &[ped.clone(), json!(true)]);
    crate::indoors::free(game, ped);
}

pub(crate) fn vector(v: [f32; 3]) -> Value {
    json!({"x": v[0], "y": v[1], "z": v[2]})
}

pub(crate) fn put(game: &Game, entity: &Value, at: [f32; 3], heading: f32) {
    game.run(
        "SET_ENTITY_COORDS_NO_OFFSET",
        &[
            entity.clone(),
            vector(at),
            json!(false),
            json!(false),
            json!(false),
            json!(0.0),
        ],
    );
    game.run("SET_ENTITY_HEADING", &[entity.clone(), json!(heading)]);
}

/// Once a frame: the stand-ins of `players` (interpolated), and none for anyone else. With
/// `shown` false (not in the server's world) there are none.
pub(crate) fn tick(game: &Game, shown: bool, players: &[(PlayerId, Transform)]) {
    let Ok(mut stand_ins) = STAND_INS.lock() else {
        return;
    };
    let gone: Vec<PlayerId> = stand_ins
        .keys()
        .filter(|id| !shown || !players.iter().any(|(player, _)| player == *id))
        .copied()
        .collect();
    for id in gone {
        if let Some(stand_in) = stand_ins.remove(&id) {
            remove(game, stand_in);
        }
    }
    if !shown {
        return;
    }
    let mut starts = 0;
    // The drivers' copies, for passengers: where each copy should be.
    let copies: Vec<(u128, [f32; 3])> = players
        .iter()
        .filter_map(|(id, pose)| {
            let ride = pose.ride().filter(|ride| ride.seat == DRIVER)?;
            let (_, car) = stand_ins.get(id)?.car.as_ref()?;
            Some((car.live()?, ride.position))
        })
        .collect();
    for (id, pose) in players {
        let model = if pose.model() == 0 {
            FALLBACK_MODEL
        } else {
            pose.model()
        };
        let stand_in = stand_ins.entry(*id).or_insert_with(|| StandIn {
            model,
            ped: Body::Loading { model, frames: 0 },
            car: None,
            tasked: None,
            jumping: false,
            seated: None,
            owned: false,
            dead: false,
        });
        let heading = pose.heading().to_degrees();
        if matches!(stand_in.ped, Body::Resting(0)) {
            stand_in.ped = Body::Loading {
                model: stand_in.model,
                frames: 0,
            };
        }
        step(
            game,
            &mut stand_in.ped,
            pose.position(),
            heading,
            false,
            &mut starts,
            &|| format!("stand-in of player {}", id.get()),
        );
        let Some(guid) = stand_in.ped.live() else {
            continue;
        };
        let ped = entity(guid);
        // Dead: it lies there until its player is alive again, then a new one is made.
        if pose.action().has(action::DEAD) {
            die(game, stand_in, &Value::Null);
            continue;
        }
        if stand_in.dead {
            game.delete(guid);
            stand_in.ped = Body::Loading {
                model: stand_in.model,
                frames: 0,
            };
            stand_in.owned = false;
            stand_in.dead = false;
            stand_in.tasked = None;
            continue;
        }
        if !stand_in.owned {
            own(game, &ped);
            stand_in.owned = true;
        }
        // In a shared vehicle: this game's copy of it seats the stand-in.
        if let Some(seated) = crate::vehicles::rider(*id) {
            leave_car(game, stand_in);
            stand_in.seated = Some(seated);
            stand_in.tasked = None;
            continue;
        }
        follow(game, stand_in, &ped, pose, &copies, &mut starts);
    }
}

/// Move one live stand-in after its player.
fn follow(
    game: &Game,
    stand_in: &mut StandIn,
    ped: &Value,
    pose: &Transform,
    copies: &[(u128, [f32; 3])],
    starts: &mut usize,
) {
    match pose.ride() {
        Some(ride) if ride.seat == DRIVER => {
            let heading = ride.rotation[2];
            let (model, car) = stand_in.car.get_or_insert((
                ride.model,
                Body::Loading {
                    model: ride.model,
                    frames: 0,
                },
            ));
            if *model != ride.model {
                if let Some(guid) = car.live() {
                    game.delete(guid);
                }
                *model = ride.model;
                *car = Body::Loading {
                    model: ride.model,
                    frames: 0,
                };
                stand_in.seated = None;
            }
            if matches!(car, Body::Resting(0)) {
                *car = Body::Loading {
                    model: *model,
                    frames: 0,
                };
            }
            step(game, car, ride.position, heading, true, starts, &|| {
                format!("car of a stand-in (model {:016X})", ride.model)
            });
            match car.live() {
                Some(guid) => {
                    let vehicle = entity(guid);
                    if stand_in.seated != Some((guid, DRIVER)) {
                        game.run(
                            "SET_ENTITY_AS_MISSION_ENTITY",
                            &[vehicle.clone(), json!(true), json!(true)],
                        );
                        game.run(
                            "SET_PED_INTO_VEHICLE",
                            &[ped.clone(), vehicle.clone(), json!(DRIVER)],
                        );
                        stand_in.seated = Some((guid, DRIVER));
                    }
                    put(game, &vehicle, ride.position, heading);
                    game.run("SET_ENTITY_VELOCITY", &[vehicle, vector(ride.velocity)]);
                }
                // Until its copy is made the driver stands where the vehicle is.
                None => put(game, ped, ride.position, heading),
            }
        }
        Some(ride) => {
            leave_car(game, stand_in);
            let copy = copies
                .iter()
                .find(|(_, at)| distance(*at, ride.position) <= PASSENGER_REACH)
                .map(|(guid, _)| *guid);
            match copy {
                Some(guid) if stand_in.seated != Some((guid, ride.seat)) => {
                    game.run(
                        "SET_PED_INTO_VEHICLE",
                        &[ped.clone(), entity(guid), json!(ride.seat)],
                    );
                    stand_in.seated = Some((guid, ride.seat));
                }
                Some(_) => {}
                None => {
                    stand_in.seated = None;
                    put(game, ped, ride.position, ride.rotation[2]);
                }
            }
        }
        None => {
            leave_car(game, stand_in);
            if stand_in.seated.take().is_some() {
                game.run(
                    "CLEAR_PED_TASKS_IMMEDIATELY",
                    &[ped.clone(), json!(false), json!(false)],
                );
                stand_in.tasked = None;
            }
            let jumping = pose.action().has(action::JUMPING);
            if jumping && !stand_in.jumping {
                game.run("TASK_JUMP", &[ped.clone(), json!(false)]);
            }
            stand_in.jumping = jumping;
            walk(game, ped, &mut stand_in.tasked, pose);
        }
    }
}

/// Move a ped this game does not simulate toward `pose` the way a stand-in on foot is moved:
/// put there when far, otherwise walked (run, sprint) there with the gait `pose` has, given a
/// new task at most every [`TASK_EVERY`] (`tasked`: when it last had one). Player stand-ins and
/// copies of shared peds another game simulates both move this way.
pub(crate) fn walk(game: &Game, ped: &Value, tasked: &mut Option<Instant>, pose: &Transform) {
    let current = game
        .vector("GET_ENTITY_COORDS", &[ped.clone(), json!(true)])
        .unwrap_or([f32::MAX; 3]);
    let since = tasked.map(|at| at.elapsed());
    match plan(current, pose, since) {
        Move::Hold => {}
        Move::Snap { at, heading } => {
            put(game, ped, at, heading);
            *tasked = None;
        }
        Move::Face { heading } => {
            game.run("SET_ENTITY_HEADING", &[ped.clone(), json!(heading)]);
            *tasked = Some(Instant::now());
        }
        Move::Walk { to, speed, heading } => {
            game.run(
                "TASK_GO_STRAIGHT_TO_COORD",
                &[
                    ped.clone(),
                    json!(to[0]),
                    json!(to[1]),
                    json!(to[2]),
                    json!(speed),
                    Value::Null,
                    json!(-1),
                    Value::Null,
                    json!(heading),
                    json!(0.25),
                    json!(0),
                ],
            );
            *tasked = Some(Instant::now());
        }
        Move::Aim { to, at } => {
            game.run(
                "TASK_GO_TO_COORD_WHILE_AIMING_AT_COORD",
                &[
                    ped.clone(),
                    vector(to),
                    vector(at),
                    json!(0.25),
                    json!(0.0),
                    json!(0),
                    json!(1),
                    json!(0),
                    Value::Null,
                ],
            );
            *tasked = Some(Instant::now());
        }
    }
}

/// The gait a ped moving at `velocity` (metres a second) has, by its speed over the ground.
pub(crate) fn gait_of(velocity: [f32; 3]) -> Gait {
    let speed = (velocity[0].powi(2) + velocity[1].powi(2)).sqrt();
    if speed < 0.3 {
        Gait::Still
    } else if speed < 2.5 {
        Gait::Walk
    } else if speed < 5.0 {
        Gait::Run
    } else {
        Gait::Sprint
    }
}

/// A shared ped's interpolated place, heading (degrees) and velocity as the pose [`walk`]
/// follows; none for a place the motion format refuses.
pub(crate) fn pose_of(at: [f32; 3], heading: f32, velocity: [f32; 3]) -> Option<Transform> {
    Transform::new(at, heading.to_radians())
        .ok()?
        .with_action(Action {
            velocity,
            gait: gait_of(velocity),
            flags: 0,
        })
        .ok()
}

/// A stand-in that no longer drives gives its copy up.
fn leave_car(game: &Game, stand_in: &mut StandIn) {
    if let Some((_, car)) = stand_in.car.take()
        && let Some(guid) = car.live()
    {
        game.delete(guid);
        if stand_in.seated.is_some_and(|(seated, _)| seated == guid) {
            stand_in.seated = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Combat;

    #[test]
    fn each_step_of_an_entity_s_making_is_told_once() {
        let what = "shared ped 4000000123 (test)";
        assert!(first(what, Told::Started));
        assert!(!first(what, Told::Started), "a retry is not told again");
        assert!(first(what, Told::Unloaded));
        assert!(first(what, Told::Live));
        assert!(!first(what, Told::Live));
        // Another entity has its own.
        assert!(first("shared ped 4000000124 (test)", Told::Started));
    }

    fn at(x: f32, gait: Gait, flags: u16) -> Transform {
        Transform::new([x, 0.0, 0.0], std::f32::consts::FRAC_PI_2)
            .unwrap()
            .with_action(Action {
                velocity: [4.0, 0.0, 0.0],
                gait,
                flags,
            })
            .unwrap()
    }

    #[test]
    fn stand_ins_walk_near_their_target_and_jump_to_it_when_far() {
        let target = at(1.0, Gait::Run, 0);
        assert_eq!(
            plan([0.0; 3], &target, None),
            Move::Walk {
                to: [2.0, 0.0, 0.0],
                speed: 2.0,
                heading: 90.0
            }
        );
        // A task is not given again sooner than every TASK_EVERY.
        assert_eq!(
            plan([0.0; 3], &target, Some(Duration::from_millis(100))),
            Move::Hold
        );
        // Far away: put there, whatever the last task.
        assert_eq!(
            plan([10.0, 0.0, 0.0], &target, Some(Duration::ZERO)),
            Move::Snap {
                at: [1.0, 0.0, 0.0],
                heading: 90.0
            }
        );
        // Standing on the spot: only turned.
        assert_eq!(
            plan([1.1, 0.0, 0.0], &at(1.0, Gait::Still, 0), None),
            Move::Face { heading: 90.0 }
        );
    }

    #[test]
    fn copies_of_peds_walk_with_the_gait_their_speed_gives() {
        assert_eq!(
            gait_of([0.1, 0.0, -3.0]),
            Gait::Still,
            "falling is not walking"
        );
        assert_eq!(gait_of([1.2, 0.5, 0.0]), Gait::Walk);
        assert_eq!(gait_of([0.0, 4.0, 0.0]), Gait::Run);
        assert_eq!(gait_of([6.0, 0.0, 0.0]), Gait::Sprint);
        // A walking copy near where it is drawn is walked there, a little ahead.
        let pose = pose_of([1.0, 0.0, 0.0], 90.0, [1.0, 0.0, 0.0]).unwrap();
        assert_eq!(
            plan([0.0; 3], &pose, None),
            Move::Walk {
                to: [1.25, 0.0, 0.0],
                speed: 1.0,
                heading: 90.0
            }
        );
        // Far from it, it is put there.
        assert!(matches!(
            plan([20.0, 0.0, 0.0], &pose, None),
            Move::Snap { .. }
        ));
        assert!(pose_of([f32::NAN, 0.0, 0.0], 0.0, [0.0; 3]).is_none());
    }

    #[test]
    fn aiming_players_walk_while_aiming() {
        let target = at(1.0, Gait::Walk, action::AIMING)
            .with_combat(Some(Combat {
                weapon: 1,
                health: 200,
                max_health: 200,
                aim: Some([5.0, 5.0, 0.0]),
            }))
            .unwrap();
        assert_eq!(
            plan([0.0; 3], &target, None),
            Move::Aim {
                to: [2.0, 0.0, 0.0],
                at: [5.0, 5.0, 0.0]
            }
        );
    }
}

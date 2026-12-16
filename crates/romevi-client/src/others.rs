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
//!
//! A stand-in heals and reports itself: one whose ped (or car) leaves the game is noticed and
//! made again after [`REMAKE_FRAMES`]; a new one is put where its player is once it is made; it
//! waits a moment for a sample that names its player's model before falling back to the story
//! player's, and follows its player's model when it changes. `framework.log` says when one is
//! removed, when it is gone and made again (each making has its number), and has a check line
//! for each 10 s after it is made and then once a minute ([`check_line`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::spawn::{Creation, Progress};
use romevi_session::{Action, DRIVER, Gait, PlayerId, Transform, action};
use serde_json::{Value, json};

use crate::game::census::Population;
use crate::game::{Game, entity};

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
/// Frames a stand-in whose ped (or car) left the game rests before it is made again: a ped the
/// game keeps removing is not made every frame.
const REMAKE_FRAMES: u32 = 30;
/// Frames a new stand-in waits for a sample that names its player's model (the first pose is
/// usually the server's spawn pose, which has none) before the story player's is used.
const MODEL_WAIT_FRAMES: u32 = 60;
/// The first check line of a stand-in comes this long after it is made, then every
/// [`CHECK_EVERY`].
const CHECK_FIRST: Duration = Duration::from_secs(10);
const CHECK_EVERY: Duration = Duration::from_secs(60);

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

    /// Whether the entity is being made: its model loading or its creation running. The game
    /// may already have an entity for it that is not the framework's yet.
    pub(crate) fn making(&self) -> bool {
        matches!(self, Self::Loading { .. } | Self::Creating(_))
    }
}

struct StandIn {
    /// The model it is made with: its player's, or the story player's; 0 while it waits for a
    /// sample that names one ([`first_model`]).
    model: u64,
    /// Frames it waited for its player's model.
    waited: u32,
    /// Which making of its player's stand-in this is (1 for the first), for the log.
    making: u32,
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
    /// Put where its player is once made ([`put`]).
    placed: bool,
    /// The copy of its vehicle was a live entity of the game on some frame (as `seen_valid`).
    car_valid: bool,
    /// Its ped was a live entity of the game on some frame since it was made: only then is a
    /// ped that is not one any more gone (one never seen live keeps its value, which the check
    /// line reports).
    seen_valid: bool,
    /// Where its player is (the pose's place), for the streets: nothing near what is being made
    /// is swept ([`making`]).
    place: [f32; 3],
    /// Another model its player has, asked for, and the frames it has been asked for.
    asking: Option<(u64, u32)>,
    /// A model that did not load in time, and the frames before it is asked for again.
    refused: Option<(u64, u32)>,
    /// When its ped was made, and when its check line was last written.
    live_since: Option<Instant>,
    checked: Option<Instant>,
    /// What it was last told, for the check line.
    told: &'static str,
}

impl StandIn {
    fn new(making: u32) -> Self {
        Self {
            model: 0,
            waited: 0,
            making,
            ped: Body::Resting(0),
            car: None,
            tasked: None,
            jumping: false,
            seated: None,
            owned: false,
            dead: false,
            placed: false,
            car_valid: false,
            seen_valid: false,
            place: [0.0; 3],
            asking: None,
            refused: None,
            live_since: None,
            checked: None,
            told: "nothing",
        }
    }

    /// Its name in the log: each making has its own, so each is told.
    fn name(&self, player: PlayerId) -> String {
        format!(
            "stand-in of player {} (making {})",
            player.get(),
            self.making
        )
    }
}

/// The stand-ins, and how many times each player's was made (kept when one is removed, so a
/// stand-in made again when its player comes back into range has a new making number).
struct StandIns {
    list: BTreeMap<PlayerId, StandIn>,
    made: BTreeMap<PlayerId, u32>,
}

static STAND_INS: Mutex<StandIns> = Mutex::new(StandIns {
    list: BTreeMap::new(),
    made: BTreeMap::new(),
});

/// A player's stand-in, if it is made.
pub(crate) fn stand_in(player: PlayerId) -> Option<u128> {
    STAND_INS.lock().ok()?.list.get(&player)?.ped.live()
}

/// Every stand-in that is made, with its player.
pub(crate) fn live() -> Vec<(PlayerId, u128)> {
    STAND_INS.lock().map_or_else(
        |_| Vec::new(),
        |stand_ins| {
            stand_ins
                .list
                .iter()
                .filter_map(|(player, stand_in)| Some((*player, stand_in.ped.live()?)))
                .collect()
        },
    )
}

/// The places of the stand-ins whose ped or car is being made: the game may have an entity
/// there that is not the framework's yet, and the streets leave what is near them alone.
pub(crate) fn making() -> Vec<[f32; 3]> {
    STAND_INS.lock().map_or_else(
        |_| Vec::new(),
        |stand_ins| {
            stand_ins
                .list
                .values()
                .filter(|stand_in| {
                    stand_in.ped.making()
                        || stand_in.car.as_ref().is_some_and(|(_, car)| car.making())
                })
                .map(|stand_in| stand_in.place)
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
    if let Some(stand_in) = stand_ins.list.get_mut(&player) {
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
    /// Made, and its value names no live entity.
    Invalid,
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
    // Shown, whatever the creation left it as (harmless when it was).
    game.run("SET_ENTITY_VISIBLE", &[ped.clone(), json!(true)]);
    game.run("RESET_ENTITY_ALPHA", std::slice::from_ref(ped));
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

/// What a frame knows besides the poses, for the stand-ins' check lines: the census taken this
/// frame (if one was), where this player is, how old a player's newest sample is (milliseconds,
/// as the server's clock goes), and the time now.
pub(crate) struct Seen<'a> {
    pub population: Option<&'a Population>,
    pub me: Option<[f32; 3]>,
    pub age: &'a dyn Fn(PlayerId) -> Option<f64>,
    pub now: Instant,
}

/// The number of `player`'s next making.
fn next_making(made: &mut BTreeMap<PlayerId, u32>, player: PlayerId) -> u32 {
    let made = made.entry(player).or_default();
    *made = made.saturating_add(1);
    *made
}

/// The model a stand-in not made yet starts with, once its player's samples have been read
/// for `waited` frames: its player's when `sampled` names one, the story player's after
/// [`MODEL_WAIT_FRAMES`] without; none while it waits.
pub(crate) fn first_model(sampled: u64, waited: u32) -> Option<u64> {
    if sampled != 0 {
        Some(sampled)
    } else if waited >= MODEL_WAIT_FRAMES {
        Some(FALLBACK_MODEL)
    } else {
        None
    }
}

/// What a live stand-in made with model `current` does when its player has `wanted` (0: the
/// sample names none): keep its ped, wait for the model to load, make it again with it
/// (`loaded`), or keep its ped after `waited` frames of asking (and ask again later).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelStep {
    Keep,
    Wait,
    Swap,
    GiveUp,
}

pub(crate) fn model_step(current: u64, wanted: u64, loaded: bool, waited: u32) -> ModelStep {
    if wanted == 0 || wanted == current {
        ModelStep::Keep
    } else if loaded {
        ModelStep::Swap
    } else if waited >= LOAD_FRAMES {
        ModelStep::GiveUp
    } else {
        ModelStep::Wait
    }
}

/// A stand-in made again, as making `making`, from `ped` (loading, or resting first): all it
/// knew of its last ped is forgotten. The car it drove, to delete.
fn restart(stand_in: &mut StandIn, ped: Body, making: u32) -> Option<u128> {
    stand_in.ped = ped;
    stand_in.making = making;
    stand_in.owned = false;
    stand_in.dead = false;
    stand_in.tasked = None;
    stand_in.seated = None;
    stand_in.jumping = false;
    stand_in.placed = false;
    stand_in.seen_valid = false;
    stand_in.car_valid = false;
    stand_in.asking = None;
    stand_in.live_since = None;
    stand_in.checked = None;
    stand_in.told = "nothing";
    stand_in.car.take().and_then(|(_, car)| car.live())
}

/// A live stand-in's ped, by whether its value names a live entity now (`valid`) and did on
/// an earlier frame (`seen_valid`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presence {
    There,
    /// It was, and is not: something removed it.
    Gone,
    /// Never seen: its value may not be one natives take (the check line says), so it is not
    /// made again (a new one would be the same).
    NeverThere,
}

fn presence(seen_valid: bool, valid: bool) -> Presence {
    match (valid, seen_valid) {
        (true, _) => Presence::There,
        (false, true) => Presence::Gone,
        (false, false) => Presence::NeverThere,
    }
}

/// A stand-in on foot that is not put where its player is yet: put there first.
fn opening(placed: bool, pose: &Transform) -> Option<Move> {
    (!placed).then(|| Move::Snap {
        at: pose.position(),
        heading: pose.heading().to_degrees(),
    })
}

/// Whether the `made`th making of a stand-in that keeps leaving the game is told: the first
/// few, then each time the count doubles.
fn worth_telling(made: u32) -> bool {
    made <= 4 || made.is_power_of_two()
}

/// Whether a stand-in made at `live_since` gets its check line now (`checked`: when it last
/// had one): [`CHECK_FIRST`] after it is made, then every [`CHECK_EVERY`].
pub(crate) fn check_due(live_since: Instant, checked: Option<Instant>, now: Instant) -> bool {
    match checked {
        None => now.saturating_duration_since(live_since) >= CHECK_FIRST,
        Some(at) => now.saturating_duration_since(at) >= CHECK_EVERY,
    }
}

/// What the check line of a stand-in reads.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Readings {
    /// Where its player is drawn, and where the game has its ped.
    pub wanted: [f32; 3],
    pub at: Option<[f32; 3]>,
    /// Where this player is.
    pub me: Option<[f32; 3]>,
    /// Its value names a live entity ([`Game::valid`]).
    pub valid: bool,
    /// The ped census's population type for it; none when the census does not have it.
    pub census: Option<u8>,
    pub mission: bool,
    pub visible: bool,
    pub on_screen: bool,
    pub alpha: Option<i64>,
    pub health: Option<i64>,
    pub outfit: Option<u32>,
    /// What it was last told.
    pub told: &'static str,
    /// How old its player's newest sample is, in milliseconds.
    pub age: Option<f64>,
}

/// The check line of `player`'s stand-in (its `making`th).
pub(crate) fn check_line(player: PlayerId, making: u32, readings: &Readings) -> String {
    let yes = |value: bool| if value { "yes" } else { "no" };
    let place = |at: [f32; 3]| format!("[{:.1}, {:.1}, {:.1}]", at[0], at[1], at[2]);
    let at = match readings.at {
        Some(at) => format!(
            "is at {} ({:.1} m)",
            place(at),
            distance(at, readings.wanted)
        ),
        None => "is at no place the game gives".to_owned(),
    };
    let me = match readings.me {
        Some(me) => format!("{:.1} m from this player", distance(readings.wanted, me)),
        None => "this player's place unknown".to_owned(),
    };
    let census = match readings.census {
        Some(population) => format!("in the ped census yes, population type {population}"),
        None => "in the ped census no".to_owned(),
    };
    let number = |value: Option<i64>| value.map_or_else(|| "unknown".to_owned(), |v| v.to_string());
    let outfit = readings
        .outfit
        .map_or_else(|| "unknown".to_owned(), |outfit| format!("{outfit:08X}"));
    let age = readings
        .age
        .map_or_else(|| "unknown".to_owned(), |age| format!("{age:.0} ms old"));
    format!(
        "stand-in of player {} check: wanted {}, {at}, {me}; valid {}; {census}; mission entity {}; \
         visible {}; on screen {}; alpha {}; health {}; outfit {outfit}; last told: {}; newest \
         sample of its player {age}; making {making}",
        player.get(),
        place(readings.wanted),
        yes(readings.valid),
        yes(readings.mission),
        yes(readings.visible),
        yes(readings.on_screen),
        number(readings.alpha),
        number(readings.health),
        readings.told,
    )
}

/// Read what the check line of a live stand-in says, and write it.
fn check(
    game: &Game,
    player: PlayerId,
    stand_in: &StandIn,
    guid: u128,
    pose: &Transform,
    seen: &Seen,
) {
    let ped = entity(guid);
    let one = std::slice::from_ref(&ped);
    let taken;
    let population = match seen.population {
        Some(population) => population,
        None => {
            taken = crate::game::census::take(game.image());
            &taken
        }
    };
    let census = crate::game::census::check(game, population, &ped, &stand_in.name(player));
    let readings = Readings {
        wanted: pose.position(),
        at: game.vector("GET_ENTITY_COORDS", &[ped.clone(), json!(true)]),
        me: seen.me,
        valid: game.valid(guid),
        census,
        mission: game.bool("IS_ENTITY_A_MISSION_ENTITY", one),
        visible: game.bool("IS_ENTITY_VISIBLE", one),
        on_screen: game.bool("IS_ENTITY_ON_SCREEN", one),
        alpha: game.int("GET_ENTITY_ALPHA", one),
        health: game.int("GET_ENTITY_HEALTH", one),
        // A hash: its 32 bits, however the native's int came back.
        outfit: game
            .int("_GET_EQUIPPED_OUTFIT_FOR_PED", one)
            .map(|outfit| outfit as u32),
        told: stand_in.told,
        age: (seen.age)(player),
    };
    tracing::info!("{}", check_line(player, stand_in.making, &readings));
}

/// Once a frame: the stand-ins of `players` (interpolated), and none for anyone else. With
/// `shown` false (not in the server's world) there are none.
pub(crate) fn tick(game: &Game, shown: bool, players: &[(PlayerId, Transform)], seen: &Seen) {
    let Ok(mut guard) = STAND_INS.lock() else {
        return;
    };
    let StandIns { list, made } = &mut *guard;
    let gone: Vec<PlayerId> = list
        .keys()
        .filter(|id| !shown || !players.iter().any(|(player, _)| player == *id))
        .copied()
        .collect();
    for id in gone {
        if let Some(stand_in) = list.remove(&id) {
            tracing::info!(
                "{}: removed ({})",
                stand_in.name(id),
                if shown {
                    "no longer in the server's view"
                } else {
                    "not in the server's world"
                }
            );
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
            let (_, car) = list.get(id)?.car.as_ref()?;
            Some((car.live()?, ride.position))
        })
        .collect();
    for (id, pose) in players {
        let stand_in = match list.entry(*id) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(StandIn::new(next_making(made, *id)))
            }
        };
        stand_in.place = pose.position();
        // Its model: its player's, once a sample names it (the first pose is usually the
        // server's spawn pose, which names none).
        if stand_in.model == 0 {
            match first_model(pose.model(), stand_in.waited) {
                Some(model) => {
                    stand_in.model = model;
                    stand_in.ped = Body::Loading { model, frames: 0 };
                }
                None => {
                    stand_in.waited += 1;
                    continue;
                }
            }
        }
        let heading = pose.heading().to_degrees();
        if matches!(stand_in.ped, Body::Resting(0)) {
            stand_in.ped = Body::Loading {
                model: stand_in.model,
                frames: 0,
            };
        }
        let name = stand_in.name(*id);
        step(
            game,
            &mut stand_in.ped,
            pose.position(),
            heading,
            false,
            &mut starts,
            &|| name.clone(),
        );
        let Some(guid) = stand_in.ped.live() else {
            continue;
        };
        if stand_in.live_since.is_none() {
            stand_in.live_since = Some(seen.now);
        }
        // Gone from the game (cleaned up, swept, removed by anything): made again after a
        // short rest, with a new making number.
        match presence(stand_in.seen_valid, game.valid(guid)) {
            Presence::There => stand_in.seen_valid = true,
            Presence::Gone => {
                if worth_telling(stand_in.making) {
                    tracing::warn!(
                        "stand-in of player {}: it is gone from the game (made {} times so far); \
                         making it again",
                        id.get(),
                        stand_in.making
                    );
                }
                let making = next_making(made, *id);
                if let Some(car) = restart(stand_in, Body::Resting(REMAKE_FRAMES), making) {
                    game.delete(car);
                }
                continue;
            }
            Presence::NeverThere => {
                if first(&name, Told::Invalid) {
                    tracing::warn!(
                        "{name}: its value {guid:032X} names no live entity of the game; the \
                         natives given it do nothing"
                    );
                }
            }
        }
        let ped = entity(guid);
        // Dead: it lies there until its player is alive again, then a new one is made.
        if pose.action().has(action::DEAD) {
            die(game, stand_in, &Value::Null);
            continue;
        }
        if stand_in.dead {
            game.delete(guid);
            let making = next_making(made, *id);
            let model = stand_in.model;
            if let Some(car) = restart(stand_in, Body::Loading { model, frames: 0 }, making) {
                game.delete(car);
            }
            continue;
        }
        // Its player's model changed (or is known now): made again with it once it is loaded,
        // the old ped kept until then.
        if follow_model(game, stand_in, pose.model(), &name) {
            game.delete(guid);
            let making = next_making(made, *id);
            let model = stand_in.model;
            if let Some(car) = restart(stand_in, Body::Loading { model, frames: 0 }, making) {
                game.delete(car);
            }
            continue;
        }
        if !stand_in.owned {
            own(game, &ped);
            stand_in.owned = true;
        }
        if let Some(live_since) = stand_in.live_since
            && check_due(live_since, stand_in.checked, seen.now)
        {
            stand_in.checked = Some(seen.now);
            check(game, *id, stand_in, guid, pose, seen);
        }
        // In a shared vehicle: this game's copy of it seats the stand-in.
        if let Some(seated) = crate::vehicles::rider(*id) {
            leave_car(game, stand_in);
            stand_in.seated = Some(seated);
            stand_in.tasked = None;
            stand_in.told = "sit in a shared vehicle";
            continue;
        }
        follow(game, stand_in, &ped, pose, &copies, &mut starts);
    }
}

/// A live stand-in whose player has model `wanted`: whether it is to be made again with it now
/// (`stand_in.model` is then the new one). The model is asked for each frame until it loads;
/// one that does not load in [`LOAD_FRAMES`] is not asked for again for [`RETRY_FRAMES`] (said
/// once), and the stand-in keeps its ped.
fn follow_model(game: &Game, stand_in: &mut StandIn, wanted: u64, name: &str) -> bool {
    if let Some((model, left)) = &mut stand_in.refused {
        if *model == wanted && *left > 0 {
            *left -= 1;
            return false;
        }
        stand_in.refused = None;
    }
    let waited = match stand_in.asking {
        Some((model, waited)) if model == wanted => waited,
        _ => 0,
    };
    let loaded = wanted != 0 && wanted != stand_in.model && {
        let key = json!(wanted as i64);
        game.run("REQUEST_MODEL", &[key.clone(), json!(false)]);
        game.bool("HAS_MODEL_LOADED", &[key])
    };
    match model_step(stand_in.model, wanted, loaded, waited) {
        ModelStep::Keep => {
            stand_in.asking = None;
            false
        }
        ModelStep::Wait => {
            stand_in.asking = Some((wanted, waited.saturating_add(1)));
            false
        }
        ModelStep::Swap => {
            tracing::info!(
                "{name}: its player's model is {wanted:016X} now (it was made as {:016X}); \
                 making it again with it",
                stand_in.model
            );
            stand_in.model = wanted;
            stand_in.asking = None;
            true
        }
        ModelStep::GiveUp => {
            if first(&format!("{name}, model {wanted:016X}"), Told::Unloaded) {
                tracing::info!(
                    "{name}: its player's model {wanted:016X} did not load in {LOAD_FRAMES} \
                     frames; it keeps {:016X}, and the model is asked for again every \
                     {RETRY_FRAMES} frames",
                    stand_in.model
                );
            }
            stand_in.asking = None;
            stand_in.refused = Some((wanted, RETRY_FRAMES));
            false
        }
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
                stand_in.car_valid = false;
            }
            // Its copy gone from the game: made again after a short rest.
            if let Some(guid) = car.live() {
                if game.valid(guid) {
                    stand_in.car_valid = true;
                } else if stand_in.car_valid {
                    tracing::warn!(
                        "the car of a stand-in (model {:016X}) is gone from the game; making it \
                         again",
                        ride.model
                    );
                    *car = Body::Resting(REMAKE_FRAMES);
                    stand_in.seated = None;
                    stand_in.car_valid = false;
                }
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
                    stand_in.told = "drive its car";
                }
                // Until its copy is made the driver stands where the vehicle is.
                None => {
                    put(game, ped, ride.position, heading);
                    stand_in.told = "put";
                }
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
                    stand_in.told = "sit in a driver's car";
                }
                Some(_) => {}
                None => {
                    stand_in.seated = None;
                    put(game, ped, ride.position, ride.rotation[2]);
                    stand_in.told = "put";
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
            // Made: put where its player is once, before it is walked (a made ped lands on a
            // ground it finds, sometimes below).
            if let Some(Move::Snap { at, heading }) = opening(stand_in.placed, pose) {
                put(game, ped, at, heading);
                stand_in.placed = true;
                stand_in.tasked = None;
            }
            let jumping = pose.action().has(action::JUMPING);
            if jumping && !stand_in.jumping {
                game.run("TASK_JUMP", &[ped.clone(), json!(false)]);
            }
            stand_in.jumping = jumping;
            if let Some(told) = walk(game, ped, &mut stand_in.tasked, pose) {
                stand_in.told = told;
            }
        }
    }
}

/// Move a ped this game does not simulate toward `pose` the way a stand-in on foot is moved:
/// put there when far, otherwise walked (run, sprint) there with the gait `pose` has, given a
/// new task at most every [`TASK_EVERY`] (`tasked`: when it last had one). Player stand-ins and
/// copies of shared peds another game simulates both move this way. What it was told (none
/// when it keeps its task), for the log.
pub(crate) fn walk(
    game: &Game,
    ped: &Value,
    tasked: &mut Option<Instant>,
    pose: &Transform,
) -> Option<&'static str> {
    let current = game
        .vector("GET_ENTITY_COORDS", &[ped.clone(), json!(true)])
        .unwrap_or([f32::MAX; 3]);
    let since = tasked.map(|at| at.elapsed());
    let told = plan(current, pose, since);
    match &told {
        Move::Hold => {}
        Move::Snap { at, heading } => {
            put(game, ped, *at, *heading);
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
                    vector(*to),
                    vector(*at),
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
    told.word()
}

impl Move {
    /// What a stand-in was told, in a word for the log (none: it keeps its task).
    fn word(&self) -> Option<&'static str> {
        match self {
            Move::Snap { .. } => Some("put"),
            Move::Walk { .. } => Some("walk"),
            Move::Aim { .. } => Some("aim"),
            Move::Face { .. } => Some("face"),
            Move::Hold => None,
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
    stand_in.car_valid = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Combat;

    #[test]
    fn a_stand_in_follows_its_player_s_model_once_it_is_loaded() {
        let (old, new) = (FALLBACK_MODEL, 0x1234_5678);
        // The same model, or a sample that names none: nothing to do.
        assert_eq!(model_step(old, old, true, 0), ModelStep::Keep);
        assert_eq!(model_step(old, 0, true, 0), ModelStep::Keep);
        // Another: wait until it is loaded, then make it again with it.
        assert_eq!(model_step(old, new, false, 0), ModelStep::Wait);
        assert_eq!(
            model_step(old, new, false, LOAD_FRAMES - 1),
            ModelStep::Wait
        );
        assert_eq!(model_step(old, new, true, 10), ModelStep::Swap);
        // Not loaded in time: the old ped stays.
        assert_eq!(model_step(old, new, false, LOAD_FRAMES), ModelStep::GiveUp);
    }

    #[test]
    fn a_new_stand_in_waits_a_moment_for_its_player_s_model() {
        assert_eq!(first_model(0x99, 0), Some(0x99));
        assert_eq!(first_model(0, 0), None);
        assert_eq!(first_model(0, MODEL_WAIT_FRAMES - 1), None);
        assert_eq!(first_model(0, MODEL_WAIT_FRAMES), Some(FALLBACK_MODEL));
        assert_eq!(first_model(0x99, MODEL_WAIT_FRAMES), Some(0x99));
    }

    #[test]
    fn a_new_stand_in_is_put_where_its_player_is_first() {
        let pose = at(4.0, Gait::Run, 0);
        let stand_in = StandIn::new(1);
        assert_eq!(
            opening(stand_in.placed, &pose),
            Some(Move::Snap {
                at: [4.0, 0.0, 0.0],
                heading: 90.0
            })
        );
        // Once put, it is walked as any other.
        assert_eq!(opening(true, &pose), None);
    }

    #[test]
    fn a_stand_in_gone_from_the_game_rests_and_is_made_again() {
        let id = PlayerId::new(3);
        let mut made = BTreeMap::new();
        let mut stand_in = StandIn::new(next_making(&mut made, id));
        stand_in.model = 0x99;
        stand_in.ped = Body::Live(5);
        assert_eq!(presence(stand_in.seen_valid, true), Presence::There);
        stand_in.seen_valid = true;
        (stand_in.owned, stand_in.placed, stand_in.dead) = (true, true, true);
        stand_in.seated = Some((9, DRIVER));
        stand_in.car = Some((7, Body::Live(9)));
        // Still there: nothing changes.
        assert_eq!(presence(stand_in.seen_valid, true), Presence::There);
        // Gone: it rests, then is made again as the second making, its car to delete.
        assert_eq!(presence(stand_in.seen_valid, false), Presence::Gone);
        let car = restart(
            &mut stand_in,
            Body::Resting(REMAKE_FRAMES),
            next_making(&mut made, id),
        );
        assert_eq!(car, Some(9));
        assert!(matches!(stand_in.ped, Body::Resting(REMAKE_FRAMES)));
        assert_eq!(stand_in.making, 2);
        assert_eq!(stand_in.model, 0x99, "made again with the same model");
        assert!(!stand_in.owned && !stand_in.placed && !stand_in.dead && !stand_in.seen_valid);
        assert!(stand_in.seated.is_none() && stand_in.car.is_none());
        // One never seen live is not made again (its value is what the check line reports).
        assert_eq!(presence(false, false), Presence::NeverThere);
        // A stand-in removed and listed again later is a new making too.
        assert_eq!(StandIn::new(next_making(&mut made, id)).making, 3);
        assert_eq!(next_making(&mut made, PlayerId::new(4)), 1);
        // A loop is told at first, then as it doubles.
        assert!((1..=4).all(worth_telling));
        assert!(!worth_telling(5) && worth_telling(8) && !worth_telling(9));
    }

    #[test]
    fn a_new_making_is_told_again() {
        let id = PlayerId::new(77);
        let (one, two) = (StandIn::new(1), StandIn::new(2));
        assert_eq!(one.name(id), "stand-in of player 77 (making 1)");
        assert!(first(&one.name(id), Told::Live));
        assert!(!first(&one.name(id), Told::Live));
        assert!(
            first(&two.name(id), Told::Live),
            "the second making is said"
        );
    }

    #[test]
    fn a_stand_in_is_checked_10_s_after_it_is_made_then_once_a_minute() {
        let made = Instant::now();
        assert!(!check_due(made, None, made));
        assert!(!check_due(made, None, made + Duration::from_secs(9)));
        assert!(check_due(made, None, made + CHECK_FIRST));
        let checked = made + CHECK_FIRST;
        assert!(!check_due(
            made,
            Some(checked),
            checked + Duration::from_secs(59)
        ));
        assert!(check_due(made, Some(checked), checked + CHECK_EVERY));
    }

    #[test]
    fn the_check_line_says_what_was_read() {
        let readings = Readings {
            wanted: [-3764.1, -421.5, 11.2],
            at: Some([-3764.1, -417.5, 11.2]),
            me: Some([-3764.1, -411.5, 11.2]),
            valid: true,
            census: Some(7),
            mission: true,
            visible: false,
            on_screen: true,
            alpha: Some(255),
            health: Some(200),
            outfit: Some(0xABCD),
            told: "walk",
            age: Some(120.4),
        };
        assert_eq!(
            check_line(PlayerId::new(4), 2, &readings),
            "stand-in of player 4 check: wanted [-3764.1, -421.5, 11.2], is at [-3764.1, -417.5, \
             11.2] (4.0 m), 10.0 m from this player; valid yes; in the ped census yes, population \
             type 7; mission entity yes; visible no; on screen yes; alpha 255; health 200; outfit \
             0000ABCD; last told: walk; newest sample of its player 120 ms old; making 2"
        );
        let unknown = Readings {
            at: None,
            me: None,
            valid: false,
            census: None,
            alpha: None,
            health: None,
            outfit: None,
            age: None,
            told: "nothing",
            ..readings
        };
        assert_eq!(
            check_line(PlayerId::new(4), 1, &unknown),
            "stand-in of player 4 check: wanted [-3764.1, -421.5, 11.2], is at no place the game \
             gives, this player's place unknown; valid no; in the ped census no; mission entity \
             yes; visible no; on screen yes; alpha unknown; health unknown; outfit unknown; last \
             told: nothing; newest sample of its player unknown; making 1"
        );
    }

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

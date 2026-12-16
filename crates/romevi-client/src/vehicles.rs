// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared vehicles, this game's side (phase 2). The server decides (`romevi-server`
//! `driving.rs`); this game shows, asks and, for the vehicles it simulates, reports.
//!
//! - **Copies.** Every shared vehicle the server's views list gets a copy in this game, made
//!   with the game's own vehicle creation. A copy this game does not simulate is put where the
//!   views have it (interpolated) each frame, and cannot be hurt here: it is invincible, and with
//!   the game hooks also a stand-in of the hooks' policy (`crate::hits`), which withholds damage
//!   and fire on it except by the server's order. Its health and wreck are the simulating game's,
//!   from that game's reports: a copy the server has as a wreck is wrecked here (with the
//!   hooks). The copy of a vehicle this game simulates is left to the game's physics and damage,
//!   and its state is reported with each sync; an explosion of it is claimed (`crate::blasts`).
//!   When the server raises a vehicle's generation (a hand-over, or a resource changed it), the
//!   simulating game takes the server's state up once.
//! - **Bringing a car in.** At the wheel of a car that is not shared (a car from traffic), the
//!   game proposes it (`vehicle.propose`); the server answers `romevi:proposal`. Accepted, the
//!   car itself becomes the shared vehicle's copy here; refused, it stays this game's own and is
//!   not proposed again.
//! - **Seats.** Getting into a shared vehicle, or moving within it, is asked
//!   (`vehicle.seat`); the server answers `romevi:seat`. Refused, the local player is stopped or
//!   taken out. Out of a vehicle the server still seats them in, the game says so
//!   (`vehicle.leave`). A resource's `romevi:seatOrder` puts the player in a seat, or out.
//! - **Natives.** A resource's native call naming a shared vehicle reaches this game's copy
//!   ([`local`]), so `_SET_ENTITY_GHOSTED` and the like work on it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use romevi_session::entity::{self, Body as State, EntityId, PackedBody, Report, status};
use romevi_session::packet::ToServer;
use romevi_session::resource::Event;
use romevi_session::{DRIVER, PlayerId};
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::{Game, entity as handle};
use crate::others::{self, Body};
use crate::telemetry::{self, Entity, Record, decision};

const PROPOSAL: &str = "romevi:proposal";
const SEAT: &str = "romevi:seat";
const SEAT_ORDER: &str = "romevi:seatOrder";
/// A seat asked for and not answered is asked again after this.
const ASK_AGAIN: Duration = Duration::from_secs(1);
/// A proposal not answered is made again after this.
const PROPOSE_AGAIN: Duration = Duration::from_secs(5);
/// Out of a vehicle the server still seats the player in this long: the server is told.
const OUT_FOR: Duration = Duration::from_millis(500);
/// Orders kept between frames.
const KEPT: usize = 64;
/// A car of the player's own let go of this shortly before the player changed routing bucket
/// left their view because of the change: it goes.
const RELEASED_WITHIN: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Order {
    Proposal {
        reference: u32,
        entity: Option<EntityId>,
        code: u32,
    },
    Seat {
        entity: EntityId,
        seat: i8,
        granted: bool,
        code: u32,
    },
    /// A resource puts the player in a seat (none: out).
    Put { entity: EntityId, seat: Option<i8> },
}

pub(crate) fn read(event: &Event) -> Option<Order> {
    let body = event.args.first()?;
    let whole = |name: &str| body.get(name)?.as_u64();
    let entity = |name: &str| EntityId::new(whole(name)?);
    let seat = |name: &str| {
        body.get(name)?
            .as_i64()
            .and_then(|seat| i8::try_from(seat).ok())
    };
    match event.name.as_str() {
        PROPOSAL => Some(Order::Proposal {
            reference: u32::try_from(whole("reference")?).ok()?,
            entity: entity("entity"),
            code: whole("code").unwrap_or(0) as u32,
        }),
        SEAT => Some(Order::Seat {
            entity: entity("entity")?,
            seat: seat("seat")?,
            granted: body.get("granted")?.as_bool()?,
            code: whole("code").unwrap_or(0) as u32,
        }),
        SEAT_ORDER => Some(Order::Put {
            entity: entity("entity")?,
            seat: seat("seat"),
        }),
        _ => None,
    }
}

/// This game's copy of a shared vehicle.
struct Copy {
    model: u64,
    body: Body,
    /// Where the views have it: while its body is being made the streets sweep nothing near.
    place: [f32; 3],
    /// The car this game proposed: the player's own, not made here.
    adopted: bool,
    /// This game simulates it.
    simulating: Option<bool>,
    /// The generation this game took up.
    generation: u32,
    /// Shown as a wreck here.
    wrecked: bool,
}

#[derive(Default)]
struct Vehicles {
    orders: VecDeque<Order>,
    outgoing: Vec<ToServer>,
    reports: Vec<Report>,
    copies: BTreeMap<EntityId, Copy>,
    /// Stand-ins seated in copies.
    riders: BTreeMap<PlayerId, (u128, i8)>,
    /// The car proposed and not answered: its reference, the car and its model, when.
    proposal: Option<(u32, u128, u64, Instant)>,
    references: u32,
    /// Cars the server would not take, or let go of: not proposed again.
    kept: BTreeSet<u128>,
    /// The seat asked for and not answered.
    asked: Option<(EntityId, i8, Instant)>,
    /// Since when the game shows the player out of the vehicle the server seats them in, and
    /// whether the server was told.
    out: Option<(Instant, bool)>,
    /// The session ended: copies go.
    reset: bool,
    /// Cars of the player's own let go of when they left the view, and when (the latest few).
    released: VecDeque<(u128, Instant)>,
    /// The player changed routing bucket: what this game brought in is the old bucket's.
    moved: bool,
}

static VEHICLES: LazyLock<Mutex<Vehicles>> = LazyLock::new(Mutex::default);

/// The session thread's share: the server's answers and orders.
pub(crate) fn orders(events: &[Event]) {
    let Ok(mut vehicles) = VEHICLES.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
        if vehicles.orders.len() == KEPT {
            vehicles.orders.pop_front();
        }
        vehicles.orders.push_back(order);
    }
}

/// For the session thread: what to ask the server.
pub(crate) fn requests() -> Vec<ToServer> {
    VEHICLES
        .lock()
        .map(|mut vehicles| std::mem::take(&mut vehicles.outgoing))
        .unwrap_or_default()
}

/// For the session thread: the state of the vehicles this game simulates, as last read.
pub(crate) fn reports() -> Vec<Report> {
    VEHICLES
        .lock()
        .map(|vehicles| vehicles.reports.clone())
        .unwrap_or_default()
}

/// The session ended: that server's vehicles go with the next frame.
pub(crate) fn clear() {
    if let Ok(mut vehicles) = VEHICLES.lock() {
        vehicles.orders.clear();
        vehicles.outgoing.clear();
        vehicles.reports.clear();
        vehicles.reset = true;
    }
}

/// The player is in another routing bucket now (`romevi:world` names it): the copies of the
/// cars they brought in stay in the old bucket's world, so they go when they leave the view,
/// and those let go of just before go too. Taken up with the next frame.
pub(crate) fn moved() {
    if let Ok(mut vehicles) = VEHICLES.lock() {
        vehicles.moved = true;
    }
}

/// This game's entity for a shared one, if it has its copy.
pub(crate) fn local(id: EntityId) -> Option<u128> {
    VEHICLES.lock().ok()?.copies.get(&id)?.body.live()
}

/// The places of the copies being made ([`Body::making`]): the streets sweep nothing near them.
pub(crate) fn making() -> Vec<[f32; 3]> {
    VEHICLES.lock().map_or_else(
        |_| Vec::new(),
        |vehicles| {
            vehicles
                .copies
                .values()
                .filter(|copy| copy.body.making())
                .map(|copy| copy.place)
                .collect()
        },
    )
}

/// Every copy this game has: the shared vehicle, this game's entity, and whether this game
/// simulates it.
pub(crate) fn copies() -> Vec<(EntityId, u128, bool)> {
    VEHICLES.lock().map_or_else(
        |_| Vec::new(),
        |vehicles| {
            vehicles
                .copies
                .iter()
                .filter_map(|(id, copy)| {
                    Some((*id, copy.body.live()?, copy.simulating == Some(true)))
                })
                .collect()
        },
    )
}

/// The shared vehicle a game entity is the copy of.
pub(crate) fn shared(guid: u128) -> Option<EntityId> {
    VEHICLES
        .lock()
        .ok()?
        .copies
        .iter()
        .find(|(_, copy)| copy.body.live() == Some(guid))
        .map(|(id, _)| *id)
}

/// `entity` (as natives give it) as telemetry names it: the shared vehicle's id, or 0.
pub(crate) fn telemetry_entity(entity: &Value) -> Entity {
    Entity::Vehicle(guid(entity).and_then(shared).map_or(0, EntityId::get))
}

/// A car of this game's own traffic the server took for the shared streets (phase 5,
/// `crate::streets`): it becomes the copy of shared vehicle `id`. When a copy was already being
/// made for it, the game's own car goes instead. False: it went.
pub(crate) fn adopt(game: &Game, id: EntityId, guid: u128, model: u64) -> bool {
    let Ok(mut vehicles) = VEHICLES.lock() else {
        return false;
    };
    let copy = vehicles.copies.entry(id).or_insert_with(|| Copy {
        model,
        body: Body::Resting(0),
        place: [0.0; 3],
        adopted: false,
        simulating: None,
        generation: 0,
        wrecked: false,
    });
    match copy.body {
        Body::Loading { .. } | Body::Resting(_) => {
            copy.body = Body::Live(guid);
            true
        }
        Body::Live(own) if own == guid => true,
        _ => {
            game.delete(guid);
            false
        }
    }
}

/// The cars of the player's own this game keeps: never proposed, never removed.
pub(crate) fn kept() -> Vec<u128> {
    VEHICLES
        .lock()
        .map(|vehicles| vehicles.kept.iter().copied().collect())
        .unwrap_or_default()
}

/// Where `player`'s stand-in sits, when it sits in a copy of a shared vehicle.
pub(crate) fn rider(player: PlayerId) -> Option<(u128, i8)> {
    VEHICLES.lock().ok()?.riders.get(&player).copied()
}

fn guid(entity: &Value) -> Option<u128> {
    u128::from_str_radix(entity.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

/// A vehicle's state as the game has it. `known` is what the server has: a wreck stays one, and
/// a parked car stays parked while nobody drives it, its engine is off and it is at rest.
pub(crate) fn state(game: &Game, vehicle: &Value, known: u16) -> Option<State> {
    let position = game.vector("GET_ENTITY_COORDS", &[vehicle.clone(), json!(true)])?;
    let rotation = game
        .vector("GET_ENTITY_ROTATION", &[vehicle.clone(), json!(2)])
        .unwrap_or_default();
    let velocity = game
        .vector("GET_ENTITY_SPEED_VECTOR", &[vehicle.clone(), json!(false)])
        .unwrap_or_default();
    let engine = game
        .float("GET_VEHICLE_ENGINE_HEALTH", std::slice::from_ref(vehicle))
        .unwrap_or(1000.0)
        .clamp(-4000.0, 1000.0);
    let body = game
        .float("GET_VEHICLE_BODY_HEALTH", std::slice::from_ref(vehicle))
        .unwrap_or(1000.0)
        .clamp(0.0, 1000.0);
    let mut flags = known & status::DESTROYED;
    if game.bool(
        "GET_IS_VEHICLE_ENGINE_RUNNING",
        std::slice::from_ref(vehicle),
    ) {
        flags |= status::ENGINE;
    }
    if game.bool("IS_VEHICLE_SIREN_ON", std::slice::from_ref(vehicle)) {
        flags |= status::SIREN;
    }
    if engine <= -4000.0 {
        flags |= status::DESTROYED;
    }
    if known & status::PARKED != 0 && parked(game, vehicle, flags, velocity) {
        flags |= status::PARKED;
    }
    let state = State {
        position,
        rotation,
        velocity,
        engine,
        body,
        flags,
    };
    state.valid().then_some(state)
}

/// The most a parked car moves, in metres a second.
const AT_REST: f32 = 0.5;

/// Whether a car is parked: its engine off (`flags` as read), at rest, and nobody at the wheel.
pub(crate) fn parked(game: &Game, vehicle: &Value, flags: u16, velocity: [f32; 3]) -> bool {
    flags & status::ENGINE == 0
        && velocity.iter().map(|v| v * v).sum::<f32>().sqrt() < AT_REST
        && game
            .entity(
                "GET_PED_IN_VEHICLE_SEAT",
                &[vehicle.clone(), json!(romevi_session::DRIVER)],
            )
            .is_none()
}

/// Put a copy where the server has it.
fn place(game: &Game, vehicle: &Value, state: &State) {
    others::put(game, vehicle, state.position, state.heading());
    game.run(
        "SET_ENTITY_VELOCITY",
        &[vehicle.clone(), others::vector(state.velocity)],
    );
}

/// Take the server's state up: where it is, and its health.
fn take_up(game: &Game, vehicle: &Value, state: &State) {
    place(game, vehicle, state);
    game.run(
        "SET_VEHICLE_ENGINE_HEALTH",
        &[vehicle.clone(), json!(state.engine)],
    );
    game.run(
        "SET_VEHICLE_BODY_HEALTH",
        &[vehicle.clone(), json!(state.body)],
    );
    let on = state.flags & status::ENGINE != 0;
    game.run(
        "SET_VEHICLE_ENGINE_ON",
        &[vehicle.clone(), json!(on), json!(true), json!(!on)],
    );
}

/// A copy of a vehicle the server has as a wreck is wrecked here too, by an explosion neither
/// seen nor heard (what is seen and heard of it came as the explosion's own order), run as an
/// order so no one claims it. Only with the hooks, which withhold its blast from the local
/// player; without them the copy stays as it was.
fn wreck(game: &Game, vehicle: &Value) {
    if !romevi_game::hooks::installed() {
        return;
    }
    romevi_game::hooks::ordered(|| {
        game.run("SET_ENTITY_INVINCIBLE", &[vehicle.clone(), json!(false)]);
        game.run(
            "EXPLODE_VEHICLE",
            &[vehicle.clone(), json!(false), json!(true)],
        );
    });
}

fn record(decision: u16, id: EntityId, value: f32, code: u32) {
    telemetry::record(Record::Decision {
        decision,
        entity: Entity::Vehicle(id.get()),
        weapon: 0,
        value,
        code,
    });
}

/// Once a frame: the copies of `entities` (the server's vehicles near this player,
/// interpolated), what this game simulates read back, and the local player's seat. `me` is
/// this player's server id; with `shown` false (not in the server's world) there are none.
pub(crate) fn tick(
    game: &Game,
    me: Option<PlayerId>,
    shown: bool,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
) {
    let Ok(mut guard) = VEHICLES.lock() else {
        return;
    };
    let vehicles = &mut *guard;
    if !shown || vehicles.reset {
        for (_, copy) in std::mem::take(&mut vehicles.copies) {
            if let Some(guid) = copy.body.live() {
                if copy.adopted {
                    vehicles.kept.insert(guid);
                } else {
                    game.delete(guid);
                }
            }
        }
        vehicles.riders.clear();
        vehicles.reports.clear();
        (vehicles.proposal, vehicles.asked, vehicles.out) = (None, None, None);
        vehicles.reset = false;
        vehicles.released.clear();
        if !shown {
            return;
        }
    }
    if std::mem::take(&mut vehicles.moved) {
        leave_bucket(game, vehicles, Instant::now());
    }
    let ped = reading.map(|reading| reading.ped.clone());
    carry_out(game, vehicles, ped.as_ref(), reading);
    // Copies of what left this game's view go.
    let listed: BTreeSet<EntityId> = entities.iter().map(|entity| entity.id).collect();
    let gone: Vec<EntityId> = vehicles
        .copies
        .keys()
        .filter(|id| !listed.contains(id))
        .copied()
        .collect();
    for id in gone {
        if let Some(copy) = vehicles.copies.remove(&id)
            && let Some(guid) = copy.body.live()
        {
            if copy.adopted {
                vehicles.kept.insert(guid);
                if vehicles.released.len() == KEPT {
                    vehicles.released.pop_front();
                }
                vehicles.released.push_back((guid, Instant::now()));
            } else {
                game.delete(guid);
            }
        }
    }
    let mut starts = 0;
    let mut reports = Vec::new();
    let mut riders = BTreeMap::new();
    for shared in entities {
        let copy = vehicles.copies.entry(shared.id).or_insert_with(|| Copy {
            model: shared.model,
            body: Body::Loading {
                model: shared.model,
                frames: 0,
            },
            place: shared.body.position,
            adopted: false,
            simulating: None,
            generation: 0,
            wrecked: false,
        });
        copy.place = shared.body.position;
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
            true,
            &mut starts,
            &|| format!("shared vehicle {}", shared.id.get()),
        );
        let Some(guid) = copy.body.live() else {
            continue;
        };
        let vehicle = handle(guid);
        let simulating = me.is_some() && shared.simulator == me;
        if copy.simulating != Some(simulating) {
            game.run(
                "SET_ENTITY_AS_MISSION_ENTITY",
                &[vehicle.clone(), json!(true), json!(true)],
            );
            // This game's own to drive and damage, or a copy only the server moves.
            game.run(
                "SET_ENTITY_INVINCIBLE",
                &[vehicle.clone(), json!(!simulating)],
            );
            if copy.simulating.is_some() {
                record(
                    decision::SIMULATION,
                    shared.id,
                    if simulating { 1.0 } else { 0.0 },
                    0,
                );
            }
            copy.simulating = Some(simulating);
        }
        if simulating {
            // A new generation (a hand-over, or a resource's change) is taken up once; the
            // car this game brought in is where it is.
            if copy.generation != shared.generation {
                if copy.generation != 0 || !copy.adopted {
                    take_up(game, &vehicle, &shared.body);
                }
                copy.generation = shared.generation;
            }
            if let Some(state) = state(game, &vehicle, shared.body.flags)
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
            place(game, &vehicle, &shared.body);
            if shared.body.flags & status::DESTROYED != 0 && !copy.wrecked {
                copy.wrecked = true;
                wreck(game, &vehicle);
            }
        }
        // The other players in it.
        for (seat, player) in &shared.seats {
            if Some(*player) == me {
                continue;
            }
            let Some(stand_in) = others::stand_in(*player) else {
                continue;
            };
            if vehicles.riders.get(player) != Some(&(guid, *seat)) {
                game.run(
                    "SET_PED_INTO_VEHICLE",
                    &[handle(stand_in), vehicle.clone(), json!(seat)],
                );
            }
            riders.insert(*player, (guid, *seat));
        }
    }
    vehicles.reports = reports;
    vehicles.riders = riders;
    if let (Some(me), Some(reading)) = (me, reading) {
        seat(game, vehicles, me, entities, reading);
    }
}

/// The player changed routing bucket: every copy is the old bucket's, the cars they brought in
/// too (gone when they leave the view, not kept), and those let go of within
/// [`RELEASED_WITHIN`] before `now` left with the change: they go now.
fn leave_bucket(game: &Game, vehicles: &mut Vehicles, now: Instant) {
    for guid in left_behind(vehicles, now) {
        game.delete(guid);
    }
}

/// What [`leave_bucket`] deletes, with the copies marked as the old bucket's.
fn left_behind(vehicles: &mut Vehicles, now: Instant) -> Vec<u128> {
    for copy in vehicles.copies.values_mut() {
        copy.adopted = false;
    }
    let mut gone = Vec::new();
    for (guid, at) in std::mem::take(&mut vehicles.released) {
        if now.saturating_duration_since(at) <= RELEASED_WITHIN {
            vehicles.kept.remove(&guid);
            gone.push(guid);
        }
    }
    gone
}

/// The server's answers and orders.
fn carry_out(game: &Game, vehicles: &mut Vehicles, ped: Option<&Value>, reading: Option<&Reading>) {
    let orders: Vec<Order> = vehicles.orders.drain(..).collect();
    for order in orders {
        match order {
            Order::Proposal {
                reference,
                entity,
                code,
            } => {
                let Some((_, car, model, _)) =
                    vehicles.proposal.filter(|(asked, ..)| *asked == reference)
                else {
                    continue;
                };
                vehicles.proposal = None;
                match entity.filter(|_| code == 0) {
                    Some(id) => {
                        vehicles.copies.insert(
                            id,
                            Copy {
                                model,
                                body: Body::Live(car),
                                place: [0.0; 3],
                                adopted: true,
                                simulating: None,
                                generation: 0,
                                wrecked: false,
                            },
                        );
                        record(decision::VEHICLE_ACCEPTED, id, 0.0, 0);
                    }
                    None => {
                        vehicles.kept.insert(car);
                        telemetry::record(Record::Decision {
                            decision: decision::VEHICLE_REFUSED,
                            entity: Entity::Vehicle(0),
                            weapon: 0,
                            value: 0.0,
                            code,
                        });
                    }
                }
            }
            Order::Seat {
                entity,
                seat,
                granted,
                code,
            } => {
                if vehicles
                    .asked
                    .is_some_and(|(asked, at, _)| (asked, at) == (entity, seat))
                {
                    vehicles.asked = None;
                }
                record(
                    if granted {
                        decision::SEAT_GRANTED
                    } else {
                        decision::SEAT_REFUSED
                    },
                    entity,
                    f32::from(seat),
                    code,
                );
                if granted {
                    continue;
                }
                // Refused: stop getting in, or get out.
                let Some(ped) = ped else { continue };
                let copy = vehicles
                    .copies
                    .get(&entity)
                    .and_then(|copy| copy.body.live());
                let inside = reading
                    .and_then(|reading| reading.vehicle.as_ref())
                    .and_then(guid);
                match copy.filter(|copy| inside == Some(*copy)) {
                    Some(copy) => {
                        game.run(
                            "TASK_LEAVE_VEHICLE",
                            &[
                                ped.clone(),
                                handle(copy),
                                json!(16),
                                json!(0),
                                json!(0),
                                json!(0),
                            ],
                        );
                    }
                    None => {
                        game.run(
                            "CLEAR_PED_TASKS",
                            &[ped.clone(), json!(false), json!(false)],
                        );
                    }
                }
            }
            Order::Put { entity, seat } => {
                let Some(ped) = ped else { continue };
                let Some(copy) = vehicles
                    .copies
                    .get(&entity)
                    .and_then(|copy| copy.body.live())
                else {
                    continue;
                };
                match seat {
                    Some(seat) => {
                        game.run(
                            "SET_PED_INTO_VEHICLE",
                            &[ped.clone(), handle(copy), json!(seat)],
                        );
                        record(decision::SEAT_ORDERED, entity, f32::from(seat), 0);
                    }
                    None => {
                        game.run(
                            "TASK_LEAVE_VEHICLE",
                            &[
                                ped.clone(),
                                handle(copy),
                                json!(0),
                                json!(0),
                                json!(0),
                                json!(0),
                            ],
                        );
                        record(decision::SEAT_ORDERED, entity, -2.0, 0);
                    }
                }
            }
        }
    }
}

/// The local player's seat: ask for the one the game puts them in, bring a car from traffic in,
/// and say when they are out.
fn seat(
    game: &Game,
    vehicles: &mut Vehicles,
    me: PlayerId,
    entities: &[entity::Shared],
    reading: &Reading,
) {
    let now = Instant::now();
    let given = entities.iter().find_map(|shared| {
        shared
            .seats
            .iter()
            .find(|(_, player)| *player == me)
            .map(|(seat, _)| (shared.id, *seat))
    });
    // In a vehicle, or getting into one: which, and the seat.
    let inside = reading
        .vehicle
        .as_ref()
        .and_then(guid)
        .zip(reading.ride.map(|ride| ride.seat));
    let entering = || {
        let vehicle = game.entity(
            "GET_VEHICLE_PED_IS_ENTERING",
            &[reading.ped.clone(), json!(false)],
        )?;
        let seat = game.int(
            "GET_SEAT_PED_IS_TRYING_TO_ENTER",
            std::slice::from_ref(&reading.ped),
        )?;
        Some((guid(&vehicle)?, i8::try_from(seat).ok()?))
    };
    let Some((car, seat)) = inside.or_else(entering) else {
        // Out of every vehicle: the server is told, once, if it still seats the player.
        match given {
            Some((id, _)) => {
                let (since, told) = vehicles.out.get_or_insert((now, false));
                if !*told && now.saturating_duration_since(*since) >= OUT_FOR {
                    vehicles.outgoing.push(ToServer::Leave { entity: id.get() });
                    *told = true;
                }
            }
            None => vehicles.out = None,
        }
        return;
    };
    vehicles.out = None;
    let shared = vehicles
        .copies
        .iter()
        .find(|(_, copy)| copy.body.live() == Some(car))
        .map(|(id, _)| *id);
    match shared {
        Some(id) => {
            let asked_now = vehicles.asked.is_some_and(|(asked, at, when)| {
                (asked, at) == (id, seat) && now.saturating_duration_since(when) < ASK_AGAIN
            });
            if given != Some((id, seat)) && !asked_now {
                vehicles.outgoing.push(ToServer::Seat {
                    entity: id.get(),
                    seat,
                });
                vehicles.asked = Some((id, seat, now));
            }
        }
        // At the wheel of a car that is not shared: propose it.
        None if inside.is_some() && seat == DRIVER && !vehicles.kept.contains(&car) => {
            let waiting = vehicles
                .proposal
                .is_some_and(|(.., when)| now.saturating_duration_since(when) < PROPOSE_AGAIN);
            if waiting {
                return;
            }
            let Some(ride) = reading.ride else { return };
            let vehicle = handle(car);
            let Some(state) = state(game, &vehicle, 0) else {
                return;
            };
            vehicles.references = vehicles.references.wrapping_add(1).max(1);
            let reference = vehicles.references;
            vehicles.outgoing.push(ToServer::Propose {
                reference,
                model: ride.model,
                position: state.position,
                rotation: state.rotation,
                velocity: state.velocity,
                engine: state.engine,
                body: state.body,
                flags: state.flags,
                seat: DRIVER,
            });
            vehicles.proposal = Some((reference, car, ride.model, now));
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_s_answers_and_orders_are_read_and_nothing_else() {
        let event = |name: &str, body: Value| Event::new(name, vec![body]).unwrap();
        assert_eq!(
            read(&event(
                PROPOSAL,
                json!({"reference": 3, "entity": 1048576, "code": 0})
            )),
            Some(Order::Proposal {
                reference: 3,
                entity: EntityId::new(1_048_576),
                code: 0
            })
        );
        assert_eq!(
            read(&event(
                PROPOSAL,
                json!({"reference": 4, "entity": 0, "code": 5})
            )),
            Some(Order::Proposal {
                reference: 4,
                entity: None,
                code: 5
            })
        );
        assert_eq!(
            read(&event(
                SEAT,
                json!({"entity": 1048577, "seat": -1, "granted": false, "code": 2})
            )),
            Some(Order::Seat {
                entity: EntityId::new(1_048_577).unwrap(),
                seat: -1,
                granted: false,
                code: 2
            })
        );
        assert_eq!(
            read(&event(SEAT_ORDER, json!({"entity": 1048577, "seat": null}))),
            Some(Order::Put {
                entity: EntityId::new(1_048_577).unwrap(),
                seat: None
            })
        );
        // A player's id is not a vehicle's, and other events are not orders.
        assert_eq!(
            read(&event(SEAT_ORDER, json!({"entity": 3, "seat": 0}))),
            None
        );
        assert_eq!(read(&event("romevi:damage", json!({}))), None);
    }

    #[test]
    fn a_bucket_change_leaves_the_player_s_cars_in_the_old_bucket() {
        let copy = |adopted| Copy {
            model: 1,
            body: Body::Live(0xAB),
            place: [0.0; 3],
            adopted,
            simulating: Some(true),
            generation: 1,
            wrecked: false,
        };
        let then = Instant::now();
        let now = then + Duration::from_secs(60);
        let mut vehicles = Vehicles::default();
        let id = |n: u64| EntityId::new(1_048_576 + n).unwrap();
        vehicles.copies.insert(id(0), copy(true));
        vehicles.copies.insert(id(1), copy(false));
        // Let go of as the change came (its view dropped it first), and long before it.
        vehicles.kept.extend([0x10, 0x20, 0x30]);
        vehicles.released.push_back((0x10, then));
        vehicles
            .released
            .push_back((0x20, then + Duration::from_millis(59_900)));
        let gone = left_behind(&mut vehicles, now);
        assert_eq!(gone, [0x20]);
        assert!(vehicles.copies.values().all(|copy| !copy.adopted));
        assert!(!vehicles.kept.contains(&0x20));
        assert!(vehicles.kept.contains(&0x10) && vehicles.kept.contains(&0x30));
        assert!(vehicles.released.is_empty());
    }
}

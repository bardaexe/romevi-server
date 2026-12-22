// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The vehicles' frame: the copies made, put and read back, the player's cars left in the old
//! routing bucket, and the server's answers and orders carried out (proposals accepted or refused,
//! seats granted, refused or ordered).

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{self, EntityId, PackedBody, Report, Take, status};
use serde_json::{Value, json};

use crate::game::local::Reading;
use crate::game::native;
use crate::game::{Game, entity as handle, making};
use crate::platform::telemetry::{self, Entity, Record, decision};
use crate::world::registry;

use super::body::{record, state, take_up, wreck};
use super::copies::{Copy, Following, VEHICLES, Vehicles, guid, publish};
use super::follow::follow;
use super::lights;
use super::orders::Order;
use super::orders::{KEPT, LEAVE_AT_ONCE, leave_flags};
use super::seat::seat;

/// A car of the player's own let go of this shortly before the player changed routing bucket
/// left their view because of the change: it goes.
pub(super) const RELEASED_WITHIN: Duration = Duration::from_secs(2);

/// Once a frame: the copies of the vehicles among `entities` (the server's entities near this
/// player, interpolated), what this game simulates read back, and the local player's seat. `me`
/// is this player's server id; with `shown` false (not in the server's world) there are none.
/// The registry has the copies afterwards.
pub(crate) fn tick(
    game: &Game,
    me: Option<PlayerId>,
    shown: bool,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
) {
    advance(game, me, shown, entities, reading);
    if let Ok(vehicles) = VEHICLES.lock() {
        publish(&vehicles);
    }
}

/// The frame's work of [`tick`], in its steps.
fn advance(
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
        drop_copies(game, vehicles);
        if !shown {
            return;
        }
    }
    if std::mem::take(&mut vehicles.moved) {
        leave_bucket(game, vehicles, Instant::now());
    }
    let ped = reading.map(|reading| reading.ped.clone());
    carry_out(game, vehicles, ped.as_ref(), reading);
    drop_gone(game, vehicles, entities);
    let mut starts = 0;
    let mut reports = Vec::new();
    let mut riders = BTreeMap::new();
    for shared in vehicles_of(entities) {
        show(
            game,
            vehicles,
            me,
            shared,
            &mut starts,
            &mut reports,
            &mut riders,
        );
    }
    vehicles.reports = reports;
    vehicles.riders = riders;
    if let (Some(me), Some(reading)) = (me, reading) {
        seat(game, vehicles, me, entities, reading);
    }
    super::radio::radios(game, vehicles, me, entities, reading, Instant::now());
    super::emergency::keep(game, vehicles, entities);
    super::state_game::states(game, vehicles, me, entities, Instant::now());
    super::condition_game::conditions(game, vehicles, me, entities, reading, Instant::now());
}

/// The vehicles among the shared `entities`, read in place: the others are the peds' and the
/// objects'.
pub(super) fn vehicles_of(entities: &[entity::Shared]) -> impl Iterator<Item = &entity::Shared> {
    entities
        .iter()
        .filter(|shared| shared.kind == entity::Kind::Vehicle)
}

/// Every copy goes (the session ended, or the player is not in the server's world); the cars
/// the player brought in are kept.
pub(super) fn drop_copies(game: &Game, vehicles: &mut Vehicles) {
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
    vehicles.lost.clear();
    (vehicles.proposal, vehicles.asked, vehicles.out) = (None, None, None);
    vehicles.reset = false;
    vehicles.released.clear();
    // No car near plays the server's station any more.
    vehicles.radios.clear();
    crate::platform::radio::set_nearest(None);
    // The cars kept go back to traffic as ordinary cars.
    super::emergency::let_go_all(game, vehicles);
}

/// Copies of the vehicles that left this game's view go.
fn drop_gone(game: &Game, vehicles: &mut Vehicles, entities: &[entity::Shared]) {
    let listed: BTreeSet<EntityId> = vehicles_of(entities).map(|entity| entity.id).collect();
    vehicles.lost.retain(|id, _| listed.contains(id));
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
}

/// One shared vehicle's copy this frame: made, simulated here or put where the views have it,
/// and the other players in it seated.
fn show(
    game: &Game,
    vehicles: &mut Vehicles,
    me: Option<PlayerId>,
    shared: &entity::Shared,
    starts: &mut usize,
    reports: &mut Vec<Report>,
    riders: &mut BTreeMap<PlayerId, (u128, i8)>,
) {
    let copy = vehicles
        .copies
        .entry(shared.id)
        .or_insert_with(|| new_copy(shared));
    copy.place = shared.body.position;
    let simulating = me.is_some() && shared.simulator == me;
    let shown = (shared.id, shared.generation, simulating);
    // Gone from the game: made again, and the server told when this game simulated it.
    if making::lost(
        game,
        &copy.body,
        shown,
        &mut vehicles.lost,
        &mut vehicles.outgoing,
    ) {
        *copy = new_copy(shared);
        return;
    }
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
        true,
        starts,
        &|| format!("shared vehicle {}", shared.id.get()),
    );
    let Some(guid) = copy.body.live() else {
        return;
    };
    let vehicle = handle(guid);
    simulate_or_follow(game, copy, &vehicle, shared, simulating, reports);
    seat_riders(game, &vehicles.riders, me, shared, guid, &vehicle, riders);
}

/// A new copy of `shared`, its model loading.
fn new_copy(shared: &entity::Shared) -> Copy {
    Copy {
        model: shared.model,
        body: making::Body::Loading {
            model: shared.model,
            frames: 0,
        },
        place: shared.body.position,
        adopted: false,
        simulating: None,
        generation: 0,
        wrecked: false,
        held: Default::default(),
        following: Following::default(),
    }
}

/// A copy this game simulates is its own to drive and damage: a new generation is taken up
/// once, and its state read back for the report. Any other is put where the views have it, and
/// wrecked with the server's.
fn simulate_or_follow(
    game: &Game,
    copy: &mut Copy,
    vehicle: &Value,
    shared: &entity::Shared,
    simulating: bool,
    reports: &mut Vec<Report>,
) {
    if copy.simulating != Some(simulating) {
        game.run(
            native!("SET_ENTITY_AS_MISSION_ENTITY"),
            &[vehicle.clone(), json!(true), json!(true)],
        );
        // This game's own to drive and damage, or a copy only the server moves; one a resource
        // made invincible stays so (`super::state`).
        let invincible = !simulating || shared.detail.vehicle_detail().invincible;
        game.run(
            native!("SET_ENTITY_INVINCIBLE"),
            &[vehicle.clone(), json!(invincible)],
        );
        lights::silence(game, vehicle, &mut copy.following.shown);
        if !copy.adopted && !shared.street {
            super::body::owned(game, vehicle);
        }
        // Its controls are this game's own now, or written again from the next body.
        copy.following.controls = Default::default();
        copy.held = Default::default();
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
        simulate(game, copy, vehicle, shared, reports);
    } else {
        let now = Instant::now();
        // Fastened here, what it is attached to moves it.
        if !crate::world::registry::entity_fastened(shared.id) {
            follow(game, vehicle, copy, shared, now);
        }
        copy.generation = shared.generation;
        show_or_wreck(game, copy, vehicle, shared, now);
    }
}

/// A copy another game simulates shows what its driver's car does, or is wrecked with it.
fn show_or_wreck(
    game: &Game,
    copy: &mut Copy,
    vehicle: &Value,
    shared: &entity::Shared,
    now: Instant,
) {
    if shared.body.flags & status::DESTROYED != 0 {
        if !copy.wrecked {
            copy.wrecked = true;
            lights::silence(game, vehicle, &mut copy.following.shown);
            wreck(game, vehicle);
        }
    } else {
        let shown = (&mut copy.following.shown, &mut copy.following.track);
        let detail = shared.detail.vehicle_detail();
        lights::show(
            game,
            vehicle,
            shown,
            (shared.id, &detail),
            &shared.body,
            now,
        );
    }
}

/// A copy this game simulates: a new generation (a hand-over, or a resource's change) taken up
/// once, as far as the server names it, and its state read back for the report. The car this
/// game brought in is where it is.
fn simulate(
    game: &Game,
    copy: &mut Copy,
    vehicle: &Value,
    shared: &entity::Shared,
    reports: &mut Vec<Report>,
) {
    let now = Instant::now();
    // A door that is off is neither opened, shut nor said to be open.
    let doors_there = !shared.detail.vehicle_detail().condition.doors_off;
    if copy.generation != shared.generation {
        if copy.generation != 0 || !copy.adopted {
            // A copy new to this game starts from the whole of the server's state.
            let mut take = if copy.generation == 0 {
                Take::ALL
            } else {
                shared.take
            };
            take.doors &= doors_there;
            let swinging = take_up(game, vehicle, &shared.body, take);
            copy.held.hold(swinging, shared.body.doors, now);
        }
        copy.generation = shared.generation;
    }
    let Some(mut state) = state(game, vehicle, shared.body.flags) else {
        return;
    };
    state.doors = copy.held.report(state.doors, now) & doors_there;
    if let Ok(body) = PackedBody::pack(&state) {
        lights::note_sent(&mut copy.following.shown, shared.id, &state, now);
        reports.push(Report {
            id: shared.id,
            generation: shared.generation,
            body,
        });
    }
}

/// The other players in it: their stand-ins seated in the copy (`seated`: where they sat last
/// frame), and listed in `riders`.
fn seat_riders(
    game: &Game,
    seated: &BTreeMap<PlayerId, (u128, i8)>,
    me: Option<PlayerId>,
    shared: &entity::Shared,
    guid: u128,
    vehicle: &Value,
    riders: &mut BTreeMap<PlayerId, (u128, i8)>,
) {
    for (seat, player) in &shared.seats {
        if Some(*player) == me {
            continue;
        }
        let Some(stand_in) = registry::stand_in(*player) else {
            continue;
        };
        if seated.get(player) != Some(&(guid, *seat)) {
            game.run(
                native!("SET_PED_INTO_VEHICLE"),
                &[handle(stand_in), vehicle.clone(), json!(seat)],
            );
        }
        riders.insert(*player, (guid, *seat));
    }
}

/// The player changed routing bucket: every copy is the old bucket's, the cars they brought in
/// too (gone when they leave the view, not kept), and those let go of within
/// [`RELEASED_WITHIN`] before `now` left with the change: they go now.
pub(super) fn leave_bucket(game: &Game, vehicles: &mut Vehicles, now: Instant) {
    for guid in left_behind(vehicles, now) {
        game.delete(guid);
    }
}

/// What [`leave_bucket`] deletes, with the copies marked as the old bucket's.
pub(super) fn left_behind(vehicles: &mut Vehicles, now: Instant) -> Vec<u128> {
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
                proposal_answered(vehicles, reference, entity, code);
            }
            Order::Seat {
                entity,
                seat,
                granted,
                code,
            } => {
                seat_answered(
                    game,
                    vehicles,
                    (ped, reading),
                    (entity, seat, granted, code),
                );
            }
            Order::Put { entity, seat, jump } => {
                put_in_seat(game, vehicles, ped, entity, (seat, jump));
            }
        }
    }
}

/// The server's answer to this game's proposal `reference`: its copy kept as shared `entity`, or
/// the car kept as this game's own (`code`: why).
fn proposal_answered(vehicles: &mut Vehicles, reference: u32, entity: Option<EntityId>, code: u32) {
    let Some((_, car, model, _)) = vehicles.proposal.filter(|(asked, ..)| *asked == reference)
    else {
        return;
    };
    vehicles.proposal = None;
    match entity.filter(|_| code == 0) {
        Some(id) => {
            vehicles.copies.insert(
                id,
                Copy {
                    model,
                    body: making::Body::Live(car),
                    place: [0.0; 3],
                    adopted: true,
                    simulating: None,
                    generation: 0,
                    wrecked: false,
                    held: Default::default(),
                    following: Following::default(),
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

/// The server's answer to a seat asked for: told, and when refused the player stops getting in,
/// or gets out.
fn seat_answered(
    game: &Game,
    vehicles: &mut Vehicles,
    (ped, reading): (Option<&Value>, Option<&Reading>),
    (entity, seat, granted, code): (EntityId, i8, bool, u32),
) {
    if vehicles
        .asked
        .is_some_and(|(asked, at, _)| (asked, at) == (entity, seat))
    {
        vehicles.asked = None;
    }
    super::board::answered(game, vehicles, ped, (entity, seat, granted), Instant::now());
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
        return;
    }
    // Refused: stop getting in, or get out.
    let Some(ped) = ped else { return };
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
                native!("TASK_LEAVE_VEHICLE"),
                &[
                    ped.clone(),
                    handle(copy),
                    json!(LEAVE_AT_ONCE),
                    json!(0),
                    json!(0),
                    json!(0),
                ],
            );
        }
        None => {
            game.run(
                native!("CLEAR_PED_TASKS"),
                &[ped.clone(), json!(false), json!(false)],
            );
        }
    }
}

/// A resource puts the player in `seat` of `entity` (none: out, at once with `jump`).
fn put_in_seat(
    game: &Game,
    vehicles: &Vehicles,
    ped: Option<&Value>,
    entity: EntityId,
    (seat, jump): (Option<i8>, bool),
) {
    let Some(ped) = ped else { return };
    let Some(copy) = vehicles
        .copies
        .get(&entity)
        .and_then(|copy| copy.body.live())
    else {
        return;
    };
    match seat {
        Some(seat) => {
            game.run(
                native!("SET_PED_INTO_VEHICLE"),
                &[ped.clone(), handle(copy), json!(seat)],
            );
            record(decision::SEAT_ORDERED, entity, f32::from(seat), 0);
        }
        None => {
            game.run(
                native!("TASK_LEAVE_VEHICLE"),
                &[
                    ped.clone(),
                    handle(copy),
                    json!(leave_flags(jump)),
                    json!(0),
                    json!(0),
                    json!(0),
                ],
            );
            record(decision::SEAT_ORDERED, entity, decision::SEAT_LEFT, 0);
        }
    }
}

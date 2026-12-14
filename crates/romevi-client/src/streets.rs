//! Shared streets, this game's side (phase 5). The server decides (`romevi-server`
//! `streets.rs`); this game's own population fills the streets, and the server shares it.
//!
//! - **Cells.** The server tells this game which cells of the map it populates
//!   (`romevi:streets`). Until it does, or while it says the streets are not shared (`on`
//!   false), the game's population is its own, as before phase 5.
//! - **Proposals.** Every [`PROBE_EVERY`] the game looks for pedestrians and cars of its own
//!   population near its player ([`PROBES`] points a turn, `GET_CLOSEST_PED` and
//!   `GET_CLOSEST_VEHICLE`: the game gives no list of them). What is in its own cells is proposed
//!   (`street.propose`), a car with its driver; what is in a cell another game populates is
//!   deleted, since the other game's copy stands for it there.
//! - **Answers.** `romevi:street`: an accepted one becomes the copy of the shared entity once
//!   the views list it (`vehicles::adopt`, `peds::adopt`), and from then on it is like any
//!   copy. One refused as a double, as not this game's, over the limits or by a resource
//!   (`SetStreetModelAllowed`, `romevi:streetEntity`) is deleted; one refused for another
//!   reason stays this game's own, and is not proposed again.
//! - **Traffic.** A street car's driver this game simulates is told to drive about
//!   (`TASK_VEHICLE_DRIVE_WANDER`) when it gets it.
//! - **Telemetry.** The cells given, the answers, and the player dealing with the streets' own
//!   (getting into a street car, hurting a street pedestrian).
//! - **Routing buckets.** The player put in another bucket (`romevi:world` names it) is in
//!   another world: what the game kept as its own, the drivers it was told about and the street
//!   entities dealt with are the old bucket's, and are forgotten ([`moved`]). The server sends
//!   the new bucket's cells.
//!
//! Unverified in the game: the natives' arguments for finding the population
//! (`GET_CLOSEST_PED`'s flags, `GET_CLOSEST_VEHICLE`'s model key and flags), whether a mission
//! entity is ever given back by them, and how the deletions look to the player.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use romevi_session::entity::{self, EntityId, Kind};
use romevi_session::packet::{Ambient, MAX_STREET_PROPOSALS, ToServer};
use romevi_session::resource::Event;
use romevi_session::{DRIVER, PlayerId};
use serde_json::{Value, json};

use crate::local::Reading;
use crate::natives::{Game, entity as handle};
use crate::telemetry::{self, Entity, Record, act, decision};

const STREETS: &str = "romevi:streets";
const ANSWER: &str = "romevi:street";
/// The game's population is looked through this often.
const PROBE_EVERY: Duration = Duration::from_millis(250);
/// Points looked at a turn, of the ring around the player.
const PROBES: usize = 4;
/// Each point finds the nearest pedestrian and car within this.
const PROBE_RADIUS: f32 = 30.0;
/// The points around the player: the player's own, then rings.
const RINGS: [(f32, usize); 4] = [(0.0, 1), (40.0, 6), (80.0, 10), (120.0, 14)];
/// What is proposed is this near the player (the server takes up to 150 m).
const REACH: f32 = 140.0;
/// An accepted one the views do not list within this is let go.
const LISTED_WITHIN: Duration = Duration::from_secs(2);
/// A refused one is not proposed again for this long.
const KEEP_OWN: Duration = Duration::from_secs(30);
/// Answers kept between frames.
const KEPT: usize = 64;
/// `TASK_VEHICLE_DRIVE_WANDER`'s speed (metres a second) and driving style (the game's
/// ordinary careful driving, 786603).
const WANDER_SPEED: f32 = 12.0;
const WANDER_STYLE: u32 = 786_603;

/// What the server said.
#[derive(Clone, Debug, PartialEq)]
enum Order {
    Cells {
        on: bool,
        /// The player's routing bucket has no population (absent from an older server: false).
        empty: bool,
        size: f32,
        cells: BTreeSet<(i32, i32)>,
    },
    Answer {
        accepted: Vec<(u32, EntityId)>,
        refused: Vec<(u32, u32)>,
    },
}

fn read(event: &Event) -> Option<Order> {
    let body = event.args.first()?;
    let pairs = |key: &str| -> Vec<(u64, i64)> {
        body.get(key)
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|pair| Some((pair.get(0)?.as_u64()?, pair.get(1)?.as_i64()?)))
                    .collect()
            })
            .unwrap_or_default()
    };
    match event.name.as_str() {
        STREETS => {
            let size = body.get("size")?.as_f64()? as f32;
            let cells = body
                .get("cells")?
                .as_array()?
                .iter()
                .filter_map(|cell| {
                    Some((
                        i32::try_from(cell.get(0)?.as_i64()?).ok()?,
                        i32::try_from(cell.get(1)?.as_i64()?).ok()?,
                    ))
                })
                .collect();
            let on = body.get("on")?.as_bool()?;
            let empty = body.get("empty").and_then(Value::as_bool).unwrap_or(false);
            (size.is_finite() && size > 0.0).then_some(Order::Cells {
                on,
                empty,
                size,
                cells,
            })
        }
        ANSWER => {
            let accepted = body
                .get("accepted")?
                .as_array()?
                .iter()
                .filter_map(|pair| {
                    Some((
                        u32::try_from(pair.get(0)?.as_u64()?).ok()?,
                        EntityId::new(pair.get(1)?.as_u64()?)?,
                    ))
                })
                .collect();
            let refused = pairs("refused")
                .into_iter()
                .filter_map(|(reference, code)| {
                    Some((u32::try_from(reference).ok()?, u32::try_from(code).ok()?))
                })
                .collect();
            Some(Order::Answer { accepted, refused })
        }
        _ => None,
    }
}

/// One of this game's own, proposed and not answered (or accepted and not listed yet).
#[derive(Clone, Copy, Debug)]
struct Proposed {
    guid: u128,
    kind: Kind,
    model: u64,
    since: Instant,
}

#[derive(Default)]
struct Streets {
    orders: VecDeque<Order>,
    outgoing: Vec<ToServer>,
    on: bool,
    /// The routing bucket has no population: the game spawns none.
    empty: bool,
    size: f32,
    cells: BTreeSet<(i32, i32)>,
    references: u32,
    proposed: BTreeMap<u32, Proposed>,
    /// Accepted, waiting for the views to list them.
    accepted: Vec<(EntityId, Proposed)>,
    /// This game's own the server would not take, and since when.
    own: BTreeMap<u128, Instant>,
    probe: usize,
    probed: Option<Instant>,
    /// Street drivers this game was told to drive about, by generation.
    driving: BTreeMap<EntityId, u32>,
    /// Street entities the player dealt with (telemetry, once each).
    dealt: BTreeSet<(EntityId, i32)>,
    reset: bool,
}

static STATE: LazyLock<Mutex<Streets>> = LazyLock::new(Mutex::default);

/// The session thread's share: the server's word.
pub(crate) fn orders(events: &[Event]) {
    let Ok(mut streets) = STATE.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
        if streets.orders.len() == KEPT {
            streets.orders.pop_front();
        }
        streets.orders.push_back(order);
    }
}

/// Whether the server said the player's routing bucket has no population: the game spawns
/// none (`crate::world` holds every density at 0).
pub(crate) fn empty() -> bool {
    STATE.lock().is_ok_and(|streets| streets.empty)
}

/// For the session thread: the proposals to send.
pub(crate) fn requests() -> Vec<ToServer> {
    STATE
        .lock()
        .map(|mut streets| std::mem::take(&mut streets.outgoing))
        .unwrap_or_default()
}

/// The session ended: the streets are this game's own again.
pub(crate) fn clear() {
    if let Ok(mut streets) = STATE.lock() {
        streets.orders.clear();
        streets.outgoing.clear();
        streets.reset = true;
    }
}

/// The player is in another routing bucket now: what this game kept of the old bucket's streets
/// is forgotten (its own population is proposed in the new one).
pub(crate) fn moved() {
    if let Ok(mut streets) = STATE.lock() {
        forget_bucket(&mut streets);
    }
}

fn forget_bucket(streets: &mut Streets) {
    streets.own.clear();
    streets.driving.clear();
    streets.dealt.clear();
}

fn cell_of(at: [f32; 3], size: f32) -> (i32, i32) {
    ((at[0] / size).floor() as i32, (at[1] / size).floor() as i32)
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The probe points around `at`.
fn points(at: [f32; 3]) -> Vec<[f32; 3]> {
    let mut points = Vec::new();
    for (radius, count) in RINGS {
        for index in 0..count {
            let angle = index as f32 / count as f32 * std::f32::consts::TAU;
            points.push([
                at[0] + radius * angle.cos(),
                at[1] + radius * angle.sin(),
                at[2],
            ]);
        }
    }
    points
}

fn guid(entity: &Value) -> Option<u128> {
    u128::from_str_radix(entity.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

fn coords(position: [f32; 3]) -> Value {
    json!({"x": position[0], "y": position[1], "z": position[2]})
}

/// Once a frame, before the copies are made: answers taken up, this game's population looked
/// through, street drivers given their drive. `entities` are the shared ones near the player.
pub(crate) fn tick(
    game: &Game,
    me: Option<PlayerId>,
    shown: bool,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
) {
    let Ok(mut guard) = STATE.lock() else {
        return;
    };
    let streets = &mut *guard;
    if !shown || streets.reset {
        let orders = std::mem::take(&mut streets.orders);
        *streets = Streets {
            orders: if streets.reset {
                VecDeque::new()
            } else {
                orders
            },
            ..Streets::default()
        };
        if !shown {
            return;
        }
    }
    let now = Instant::now();
    while let Some(order) = streets.orders.pop_front() {
        match order {
            Order::Cells {
                on,
                empty,
                size,
                cells,
            } => {
                telemetry::record(Record::Decision {
                    decision: decision::STREET_CELLS,
                    entity: Entity::None,
                    weapon: 0,
                    value: cells.len() as f32,
                    code: u32::from(on),
                });
                (streets.on, streets.empty, streets.size, streets.cells) = (on, empty, size, cells);
            }
            Order::Answer { accepted, refused } => {
                answered(game, streets, &accepted, &refused, now);
            }
        }
    }
    // Accepted ones become copies once listed; those never listed go.
    let listed: BTreeMap<EntityId, &entity::Shared> =
        entities.iter().map(|shared| (shared.id, shared)).collect();
    let mut waiting = Vec::new();
    for (id, own) in std::mem::take(&mut streets.accepted) {
        if listed.contains_key(&id) {
            match own.kind {
                Kind::Vehicle => crate::vehicles::adopt(game, id, own.guid, own.model),
                _ => crate::peds::adopt(game, id, own.guid, own.model),
            };
        } else if now.saturating_duration_since(own.since) > LISTED_WITHIN {
            game.delete(own.guid);
        } else {
            waiting.push((id, own));
        }
    }
    streets.accepted = waiting;
    drive(game, streets, me, entities);
    if !streets.on
        || streets
            .probed
            .is_some_and(|at| now.saturating_duration_since(at) < PROBE_EVERY)
    {
        return;
    }
    streets.probed = Some(now);
    let Some(reading) = reading else {
        return;
    };
    dealt(game, streets, reading, &listed);
    streets
        .own
        .retain(|_, since| now.saturating_duration_since(*since) < KEEP_OWN);
    let ring = points(reading.position);
    let mut found = Vec::new();
    for _ in 0..PROBES {
        let point = ring[streets.probe % ring.len()];
        streets.probe = streets.probe.wrapping_add(1);
        if let Some(ped) = game
            .call(
                "GET_CLOSEST_PED",
                &[
                    coords(point),
                    json!(PROBE_RADIUS),
                    json!(true),
                    json!(true),
                    json!({"out": "entity"}),
                    json!(false),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            )
            .and_then(|results| results.get(1).cloned())
        {
            found.push((Kind::Ped, ped));
        }
        if let Some(car) = game.entity(
            "GET_CLOSEST_VEHICLE",
            &[coords(point), json!(PROBE_RADIUS), json!(0), json!(70)],
        ) {
            found.push((Kind::Vehicle, car));
        }
    }
    let mut proposals = Vec::new();
    for (kind, entity) in found {
        if proposals.len() + 2 > MAX_STREET_PROPOSALS {
            break;
        }
        consider(game, streets, reading, kind, &entity, now, &mut proposals);
    }
    if !proposals.is_empty() {
        streets.outgoing.push(ToServer::Street {
            entities: proposals,
        });
    }
}

/// What the server answered.
fn answered(
    game: &Game,
    streets: &mut Streets,
    accepted: &[(u32, EntityId)],
    refused: &[(u32, u32)],
    now: Instant,
) {
    if !accepted.is_empty() {
        telemetry::record(Record::Decision {
            decision: decision::STREET_ACCEPTED,
            entity: Entity::None,
            weapon: 0,
            value: accepted.len() as f32,
            code: 0,
        });
    }
    for (reference, id) in accepted {
        if let Some(own) = streets.proposed.remove(reference) {
            streets.accepted.push((*id, Proposed { since: now, ..own }));
        }
    }
    for (reference, code) in refused {
        telemetry::record(Record::Decision {
            decision: decision::STREET_REFUSED,
            entity: Entity::None,
            weapon: 0,
            value: 1.0,
            code: *code,
        });
        let Some(own) = streets.proposed.remove(reference) else {
            continue;
        };
        // A double, another game's cell, the street full, or a resource's refusal: the shared
        // ones stand for it, or the server's owner does not want it. Otherwise it stays this
        // game's own.
        if matches!(code, 4 | 5 | 11 | 12) {
            game.delete(own.guid);
        } else {
            streets.own.insert(own.guid, now);
        }
    }
    // Proposals never answered are let be.
    streets
        .proposed
        .retain(|_, own| now.saturating_duration_since(own.since) < LISTED_WITHIN * 5);
}

/// One of the game's own found near the player: proposed when in this game's cells, deleted
/// when in another's.
fn consider(
    game: &Game,
    streets: &mut Streets,
    reading: &Reading,
    kind: Kind,
    entity: &Value,
    now: Instant,
    proposals: &mut Vec<Ambient>,
) {
    let Some(own) = guid(entity) else {
        return;
    };
    if entity == &reading.ped
        || reading.vehicle.as_ref() == Some(entity)
        || streets.own.contains_key(&own)
        || streets.proposed.values().any(|p| p.guid == own)
        || streets.accepted.iter().any(|(_, p)| p.guid == own)
        || game.bool("IS_ENTITY_A_MISSION_ENTITY", std::slice::from_ref(entity))
        || (kind == Kind::Ped && game.bool("IS_PED_A_PLAYER", std::slice::from_ref(entity)))
    {
        return;
    }
    let Some(position) = game.vector("GET_ENTITY_COORDS", &[entity.clone(), json!(true)]) else {
        return;
    };
    // A pedestrian in a car comes with the car (its driver), or not at all.
    if kind == Kind::Ped
        && game.bool(
            "IS_PED_IN_ANY_VEHICLE",
            &[entity.clone(), json!(false), json!(false), json!(false)],
        )
    {
        return;
    }
    let driver = (kind == Kind::Vehicle)
        .then(|| game.entity("GET_PED_IN_VEHICLE_SEAT", &[entity.clone(), json!(DRIVER)]))
        .flatten()
        .filter(|ped| !game.bool("IS_PED_A_PLAYER", std::slice::from_ref(ped)));
    if !streets.cells.contains(&cell_of(position, streets.size)) {
        // Another game populates it: its copies stand for this.
        if let Some(driver) = driver.as_ref().and_then(guid) {
            game.delete(driver);
        }
        game.delete(own);
        return;
    }
    if distance(position, reading.position) > REACH {
        return;
    }
    let model = game
        .int("GET_ENTITY_MODEL", std::slice::from_ref(entity))
        .unwrap_or(0) as u64;
    if model == 0 {
        return;
    }
    let rotation = game
        .vector("GET_ENTITY_ROTATION", &[entity.clone(), json!(2)])
        .unwrap_or_default();
    let velocity = game
        .vector("GET_ENTITY_SPEED_VECTOR", &[entity.clone(), json!(false)])
        .unwrap_or_default();
    let (engine, body) = match kind {
        Kind::Vehicle => (
            game.float("GET_VEHICLE_ENGINE_HEALTH", std::slice::from_ref(entity))
                .unwrap_or(1000.0),
            game.float("GET_VEHICLE_BODY_HEALTH", std::slice::from_ref(entity))
                .unwrap_or(1000.0),
        ),
        _ => (
            game.int("GET_ENTITY_HEALTH", std::slice::from_ref(entity))
                .unwrap_or(200) as f32,
            0.0,
        ),
    };
    streets.references = streets.references.wrapping_add(1).max(1);
    let reference = streets.references;
    proposals.push(Ambient {
        reference,
        kind: kind.code(),
        model,
        position,
        rotation,
        velocity,
        engine,
        body,
        flags: 0,
        seat: None,
    });
    streets.proposed.insert(
        reference,
        Proposed {
            guid: own,
            kind,
            model,
            since: now,
        },
    );
    if let Some(driver) = driver
        && let Some(driver_guid) = guid(&driver)
    {
        let model = game
            .int("GET_ENTITY_MODEL", std::slice::from_ref(&driver))
            .unwrap_or(0) as u64;
        if model == 0 {
            return;
        }
        streets.references = streets.references.wrapping_add(1).max(1);
        let seated = streets.references;
        proposals.push(Ambient {
            reference: seated,
            kind: Kind::Ped.code(),
            model,
            position,
            rotation,
            velocity,
            engine: game
                .int("GET_ENTITY_HEALTH", std::slice::from_ref(&driver))
                .unwrap_or(200) as f32,
            body: 0.0,
            flags: 0,
            seat: Some((reference, DRIVER)),
        });
        streets.proposed.insert(
            seated,
            Proposed {
                guid: driver_guid,
                kind: Kind::Ped,
                model,
                since: now,
            },
        );
    }
}

/// The street drivers this game simulates drive about: told once a generation.
fn drive(game: &Game, streets: &mut Streets, me: Option<PlayerId>, entities: &[entity::Shared]) {
    let Some(me) = me else {
        return;
    };
    let mut driving = BTreeMap::new();
    for car in entities
        .iter()
        .filter(|e| e.street && e.kind == Kind::Vehicle && e.simulator == Some(me))
    {
        let Some(driver) = car
            .seats
            .iter()
            .find(|(seat, _)| *seat == DRIVER)
            .and_then(|(_, holder)| EntityId::new(holder.get()))
        else {
            continue;
        };
        if streets.driving.get(&driver) != Some(&car.generation)
            && let (Some(ped), Some(vehicle)) =
                (crate::peds::local(driver), crate::vehicles::local(car.id))
        {
            game.run(
                "TASK_VEHICLE_DRIVE_WANDER",
                &[
                    handle(ped),
                    handle(vehicle),
                    json!(WANDER_SPEED),
                    json!(WANDER_STYLE),
                    json!(false),
                ],
            );
        }
        driving.insert(driver, car.generation);
    }
    streets.driving = driving;
}

/// The player dealing with the streets' own: in a street car (`arg` 1), or having hurt a
/// street pedestrian (`arg` 2). Once each.
fn dealt(
    game: &Game,
    streets: &mut Streets,
    reading: &Reading,
    listed: &BTreeMap<EntityId, &entity::Shared>,
) {
    let dealt = &mut streets.dealt;
    // Forget what is no longer near.
    dealt.retain(|(id, _)| listed.contains_key(id));
    let mut deal = |id: EntityId, kind: Kind, arg: i32| {
        if dealt.insert((id, arg)) {
            telemetry::record(Record::Action {
                action: act::STREET,
                weapon: reading.weapon,
                entity: match kind {
                    Kind::Vehicle => Entity::Vehicle(id.get()),
                    _ => Entity::Ped(id.get()),
                },
                arg,
            });
        }
    };
    if let Some(car) = reading
        .vehicle
        .as_ref()
        .and_then(guid)
        .and_then(crate::vehicles::shared)
        .filter(|id| listed.get(id).is_some_and(|shared| shared.street))
    {
        deal(car, Kind::Vehicle, 1);
    }
    for (id, ped, _) in crate::peds::copies() {
        if listed.get(&id).is_some_and(|shared| shared.street)
            && game.bool(
                "HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY",
                &[handle(ped), reading.ped.clone(), json!(true), json!(false)],
            )
        {
            deal(id, Kind::Ped, 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_bucket_forgets_the_old_one_s_streets() {
        let id = EntityId::new(1_048_576).unwrap();
        let mut streets = Streets {
            on: true,
            size: 128.0,
            ..Streets::default()
        };
        streets.own.insert(7, Instant::now());
        streets.driving.insert(id, 2);
        streets.dealt.insert((id, 1));
        forget_bucket(&mut streets);
        assert!(streets.own.is_empty() && streets.driving.is_empty() && streets.dealt.is_empty());
        // The cells stay until the server sends the new bucket's.
        assert!(streets.on);
    }

    #[test]
    fn the_server_s_word_is_read() {
        let cells = Event::new(
            STREETS,
            vec![json!({"on": true, "size": 128.0, "cells": [[0, 0], [-1, 2]], "peds": 12, "vehicles": 8})],
        )
        .unwrap();
        assert_eq!(
            read(&cells),
            Some(Order::Cells {
                on: true,
                empty: false,
                size: 128.0,
                cells: [(0, 0), (-1, 2)].into_iter().collect(),
            })
        );
        // A routing bucket without population.
        let empty = Event::new(
            STREETS,
            vec![json!({"on": false, "empty": true, "size": 128.0, "cells": []})],
        )
        .unwrap();
        assert!(matches!(
            read(&empty),
            Some(Order::Cells { on: false, empty: true, ref cells, .. }) if cells.is_empty()
        ));
        let answer = Event::new(
            ANSWER,
            vec![json!({"accepted": [[3, 1_048_576]], "refused": [[4, 11], [5, 12]]})],
        )
        .unwrap();
        assert_eq!(
            read(&answer),
            Some(Order::Answer {
                accepted: vec![(3, EntityId::new(1 << 20).unwrap())],
                refused: vec![(4, 11), (5, 12)],
            })
        );
        assert_eq!(
            read(
                &Event::new(STREETS, vec![json!({"on": true, "size": 0.0, "cells": []})]).unwrap()
            ),
            None
        );
    }

    #[test]
    fn cells_and_probe_points() {
        assert_eq!(cell_of([-1.0, 130.0, 0.0], 128.0), (-1, 1));
        let ring = points([0.0; 3]);
        assert_eq!(ring.len(), 31);
        assert!(ring.iter().all(|p| distance(*p, [0.0; 3]) <= 120.0 + 1e-3));
    }
}

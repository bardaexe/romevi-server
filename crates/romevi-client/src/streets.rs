// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets, this game's side (phase 5). The server decides (`romevi-server`
//! `streets.rs`); this game's own population fills the streets, and the server shares it.
//!
//! - **Cells.** The server tells this game which cells of the map it populates
//!   (`romevi:streets`). Until it does, or while it says the streets are not shared (`on`
//!   false), the game's population is its own, as before phase 5.
//! - **Finding the population.** Every census of the game's pools (`crate::game::census`, every
//!   250 ms) lists the game's live vehicles and peds, read from memory. Only the game's own
//!   ambient population is considered: population types 2 to 5 (`romevi_game::pools::ambient`),
//!   never the player's ped, car or last car, the cars the player kept, the copies of shared
//!   entities or other players' stand-ins (all by address), nor anything
//!   `IS_ENTITY_A_MISSION_ENTITY` says a script owns. An entity is dealt with once two censuses
//!   in a row found it. Nothing is searched for with natives (`GET_CLOSEST_*`), and a census that
//!   does not add up is not used.
//! - **Proposals.** Parked and empty cars are proposed like any other, a car with every seat's
//!   occupant (`GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS`, `GET_PED_IN_VEHICLE_SEAT`, each occupant
//!   matched to the census); a car someone not of the population sits in is left alone. A car
//!   nobody sits in, with its engine off and at rest, is proposed parked (`status::PARKED`).
//!   What is within [`REACH`] in this game's own cells is proposed (`street.propose`, nearest
//!   first, a car and its people in the same one); what is in a cell another game populates is
//!   deleted, since the other game's copy stands for it there.
//! - **Deleting.** A deletion is checked at the next census a second on: one still there is made
//!   the framework's (`SET_ENTITY_AS_MISSION_ENTITY`) and deleted again; one still there after
//!   that is left alone, and counted in the log. Nothing within [`MAKING_REACH`] of a stand-in
//!   or copy being made is dealt with (the game may have its entity before it is the
//!   framework's), and a deletion that is the framework's own by its check is dropped.
//! - **Answers.** `romevi:street`: an accepted one becomes the copy of the shared entity once
//!   the views list it (`vehicles::adopt`, `peds::adopt`), and from then on it is like any
//!   copy. One refused as a double, as not this game's, over the limits or by a resource
//!   (`SetStreetModelAllowed`, `romevi:streetEntity`) is deleted; one refused for another
//!   reason stays this game's own, and is not proposed again for a while. One the census no
//!   longer finds is forgotten.
//! - **An empty routing bucket** (`empty`): the game spawns nothing (`crate::world::spawn`), and every
//!   census sweeps away what its own population had made, by the same rules: only what is
//!   proven the game's ambient population, never what the server, a resource or the framework
//!   made, nor anything shared.
//! - **Appearance.** A proposal carries how the entity looks, as far as natives in the table
//!   read it: a pedestrian's outfit (`_GET_EQUIPPED_OUTFIT_FOR_PED`), a car's dirt
//!   (`GET_VEHICLE_DIRT_LEVEL`). The other games ask for it (`street.appearance`, answered
//!   `romevi:appearance`) for each copy of the streets' own they make, and give it to the copy
//!   once (`_SET_PRESET_OUTFIT_FOR_PED`, which takes only an outfit the game knows;
//!   `SET_VEHICLE_DIRT_LEVEL`). The table has no natives for a car's colours or plate text,
//!   so those are the copy's game's own.
//! - **Traffic.** A street car's driver this game simulates is told to drive about
//!   (`TASK_VEHICLE_DRIVE_WANDER`) when it gets it.
//! - **Telemetry.** The cells given, the answers, and the player dealing with the streets' own
//!   (getting into a street car, hurting a street pedestrian).
//! - **Routing buckets.** The player put in another bucket (`romevi:world` names it) is in
//!   another world: what the game kept as its own, the drivers it was told about and the street
//!   entities dealt with are the old bucket's, and are forgotten ([`moved`]). The server sends
//!   the new bucket's cells.
//!
//! To be confirmed in the game: the population types the census sees (the diagnostic logs
//! them), how the deletions look to the player, and whether a plain `DELETE_ENTITY` removes the
//! game's own (the log counts the ones that needed a second try), and whether the outfit the
//! getter reads is one the setter puts on (the log counts the outfits put on and refused).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use romevi_game::pools;
use romevi_session::entity::{self, EntityId, Kind, status};
use romevi_session::packet::{
    Ambient, Appearance, MAX_APPEARANCES, MAX_STREET_PROPOSALS, ToServer,
};
use romevi_session::resource::Event;
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};
use serde_json::{Value, json};

use crate::game::census::Population;
use crate::game::local::Reading;
use crate::game::{Game, entity as handle};

/// An entity as natives take it.
fn handle_value(guid: u128) -> Value {
    handle(guid)
}
use crate::telemetry::{self, Entity, Record, act, decision};

const STREETS: &str = "romevi:streets";
const ANSWER: &str = "romevi:street";
const APPEARANCE: &str = "romevi:appearance";
/// An appearance not answered is asked for again after this.
const ASK_AGAIN: Duration = Duration::from_secs(5);
/// What is proposed is this near the player (the server takes up to 150 m).
const REACH: f32 = 140.0;
/// An accepted one the views do not list within this is let go.
const LISTED_WITHIN: Duration = Duration::from_secs(2);
/// A refused one is not proposed again for this long.
const KEEP_OWN: Duration = Duration::from_secs(30);
/// A deletion is checked this long after.
const CHECK_DELETION: Duration = Duration::from_secs(1);
/// Nothing this near (over the ground) a stand-in or copy being made is swept or deleted: the
/// game may already have its entity, and it is not the framework's yet.
const MAKING_REACH: f32 = 5.0;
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
    /// How the streets' own asked about look.
    Appearance(Vec<(EntityId, Appearance)>),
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
        APPEARANCE => Some(Order::Appearance(
            body.get("looks")?
                .as_array()?
                .iter()
                .filter_map(|look| {
                    let id = EntityId::new(look.get(0)?.as_u64()?)?;
                    let outfit = u32::try_from(look.get(1)?.as_u64()?).ok()?;
                    let dirt = look.get(2)?.as_f64().map(|dirt| dirt as f32);
                    Some((id, Appearance { outfit, dirt }.checked()))
                })
                .collect(),
        )),
        _ => None,
    }
}

/// One of this game's own, proposed and not answered (or accepted and not listed yet).
#[derive(Clone, Copy, Debug)]
struct Proposed {
    guid: u128,
    /// Its pool handle, as the census has it.
    handle: u32,
    kind: Kind,
    model: u64,
    since: Instant,
}

/// One of this game's own being deleted.
#[derive(Clone, Copy, Debug)]
struct Deleting {
    guid: u128,
    since: Instant,
    /// Made the framework's and deleted again.
    again: bool,
}

/// How the deletions went, for the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Deletions {
    first: u32,
    again: u32,
    stuck: u32,
    /// Queued for deletion, then found to be the framework's own (a stand-in or copy that was
    /// being made): left alone.
    spared: u32,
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
    /// This game's own the server would not take (or that cannot be proposed), by pool handle,
    /// and since when.
    own: BTreeMap<u32, Instant>,
    /// The game's ambient population the last census found, by pool handle: what two censuses
    /// in a row agree on is dealt with.
    seen: BTreeSet<u32>,
    /// Deleted, and not gone yet, by pool handle.
    deleting: BTreeMap<u32, Deleting>,
    /// What two deletions did not remove: left alone.
    stuck: BTreeSet<u32>,
    deletions: Deletions,
    /// Street drivers this game was told to drive about, by generation.
    driving: BTreeMap<EntityId, u32>,
    /// Street entities the player dealt with (telemetry, once each).
    dealt: BTreeSet<(EntityId, i32)>,
    dressing: Dressing,
    reset: bool,
}

/// The copies of the streets' own made to look as the entity their game proposed.
#[derive(Default)]
struct Dressing {
    /// What the server said, by shared entity.
    known: BTreeMap<EntityId, Appearance>,
    /// Asked about, and when.
    asked: BTreeMap<EntityId, Instant>,
    /// The copy an appearance was given to, by shared entity.
    dressed: BTreeMap<EntityId, u128>,
    /// Outfits put on, and outfits the game refused (one it does not know), for the log.
    worn: u32,
    refused: u32,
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
/// none (`crate::world::spawn` holds every density at 0).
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
    streets.dressing = Dressing::default();
    streets.own.clear();
    streets.driving.clear();
    streets.dealt.clear();
    streets.seen.clear();
}

fn cell_of(at: [f32; 3], size: f32) -> (i32, i32) {
    ((at[0] / size).floor() as i32, (at[1] / size).floor() as i32)
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn guid(entity: &Value) -> Option<u128> {
    u128::from_str_radix(entity.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

/// Once a frame, before the copies are made: answers taken up, this game's population dealt
/// with when a census was taken (`population`), street drivers given their drive. `entities`
/// are the shared ones near the player.
pub(crate) fn tick(
    game: &Game,
    me: Option<PlayerId>,
    shown: bool,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
    population: Option<&Population>,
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
            Order::Appearance(looks) => {
                for (id, appearance) in looks {
                    streets.dressing.asked.remove(&id);
                    streets.dressing.known.insert(id, appearance);
                }
            }
        }
    }
    // Accepted ones become copies once listed; those never listed go.
    let listed: BTreeMap<EntityId, &entity::Shared> =
        entities.iter().map(|shared| (shared.id, shared)).collect();
    let mut waiting = Vec::new();
    for (id, own) in std::mem::take(&mut streets.accepted) {
        if listed.contains_key(&id) {
            // This game's own looks as it did.
            streets.dressing.dressed.insert(id, own.guid);
            match own.kind {
                Kind::Vehicle => crate::vehicles::adopt(game, id, own.guid, own.model),
                _ => crate::peds::adopt(game, id, own.guid, own.model),
            };
        } else if now.saturating_duration_since(own.since) > LISTED_WITHIN {
            delete(game, streets, own.handle, own.guid, now);
        } else {
            waiting.push((id, own));
        }
    }
    streets.accepted = waiting;
    if let Some(ask) = dress(game, &mut streets.dressing, &listed, now) {
        streets.outgoing.push(ask);
    }
    drive(game, streets, me, entities);
    let (Some(reading), Some(population)) = (reading, population) else {
        return;
    };
    if streets.on {
        dealt(game, streets, reading, &listed);
    }
    // Nothing is done with a census that is not trusted (`crate::game::census` says why).
    let (Ok(vehicles), Ok(peds)) = (&population.vehicles, &population.peds) else {
        streets.seen.clear();
        return;
    };
    if !streets.on && !streets.empty {
        streets.seen.clear();
        return;
    }
    let census = Census { vehicles, peds };
    forget_gone(streets, &census);
    // What is the framework's, or near what it is making, is never deleted.
    let known = framework_known(game, reading);
    let making = making();
    check_deletions(
        game,
        streets,
        &census,
        &Framework {
            known: &known,
            making: &making,
        },
        now,
    );
    streets
        .own
        .retain(|_, since| now.saturating_duration_since(*since) < KEEP_OWN);
    let seen: BTreeSet<u32> = census.ambient().map(|(_, found)| found.handle).collect();
    let agreed: BTreeSet<u32> = seen.intersection(&streets.seen).copied().collect();
    streets.seen = seen;
    let mut look = Look {
        game,
        streets,
        census: &census,
        known: &known,
        making: &making,
        agreed: &agreed,
        reading,
        now,
    };
    if look.streets.empty {
        look.sweep();
    } else {
        let proposals = look.discover();
        if !proposals.is_empty() {
            streets.outgoing.push(ToServer::Street {
                entities: proposals,
            });
        }
    }
}

/// Both pools of one census, trusted.
struct Census<'a> {
    vehicles: &'a pools::Census,
    peds: &'a pools::Census,
}

impl Census<'_> {
    /// Whether the census found the entity whose pool handle is `handle`.
    fn has(&self, handle: u32) -> bool {
        self.find(handle).is_some()
    }

    /// The entity whose pool handle is `handle`, if the census found it.
    fn find(&self, handle: u32) -> Option<&pools::Found> {
        self.vehicles
            .by_handle(handle)
            .or_else(|| self.peds.by_handle(handle))
    }

    /// The game's ambient population it found, vehicles first.
    fn ambient(&self) -> impl Iterator<Item = (Kind, &pools::Found)> {
        self.vehicles
            .found
            .iter()
            .map(|found| (Kind::Vehicle, found))
            .chain(self.peds.found.iter().map(|found| (Kind::Ped, found)))
            .filter(|(_, found)| pools::ambient(found.population))
    }
}

/// What the census no longer finds is forgotten.
fn forget_gone(streets: &mut Streets, census: &Census) {
    streets.proposed.retain(|_, own| census.has(own.handle));
    streets.accepted.retain(|(_, own)| census.has(own.handle));
    streets.own.retain(|handle, _| census.has(*handle));
    streets.stuck.retain(|handle| census.has(*handle));
}

/// The addresses of what is never the streets': the player's ped, car and last car, the cars
/// the player kept, every copy of a shared vehicle or ped, other players' stand-ins.
fn framework_known(game: &Game, reading: &Reading) -> BTreeSet<u64> {
    let image = game.image();
    let mut values: Vec<u128> = Vec::new();
    values.extend(guid(&reading.ped));
    values.extend(reading.vehicle.as_ref().and_then(guid));
    values.extend(
        game.entity("GET_PLAYERS_LAST_VEHICLE", &[])
            .as_ref()
            .and_then(guid),
    );
    values.extend(crate::vehicles::kept());
    values.extend(
        crate::vehicles::copies()
            .into_iter()
            .map(|(_, guid, _)| guid),
    );
    values.extend(crate::peds::copies().into_iter().map(|(_, guid, _)| guid));
    values.extend(crate::others::live().into_iter().map(|(_, guid)| guid));
    values
        .into_iter()
        // SAFETY: from the features' tick, inside the framework's script scope on the game's
        // main thread (`Game::new`'s promise).
        .filter_map(|value| unsafe { romevi_game::hooks::entity_address(image, value) })
        .collect()
}

/// The places of the stand-ins and copies being made (`Body::making`).
fn making() -> Vec<[f32; 3]> {
    let mut places = crate::others::making();
    places.extend(crate::peds::making());
    places.extend(crate::vehicles::making());
    places
}

/// Whether `position` is within [`MAKING_REACH`] of a place where the framework makes
/// something.
fn near_making(position: [f32; 3], making: &[[f32; 3]]) -> bool {
    making
        .iter()
        .any(|place| distance(*place, position) <= MAKING_REACH)
}

/// What is the framework's: the addresses [`framework_known`] gives, and the places it makes
/// something at.
struct Framework<'a> {
    known: &'a BTreeSet<u64>,
    making: &'a [[f32; 3]],
}

impl Framework<'_> {
    fn has(&self, found: &pools::Found) -> bool {
        self.known.contains(&found.address) || near_making(found.position, self.making)
    }
}

/// What becomes of a deletion at a census: it went, it is the framework's own now (left
/// alone), it waits for its check, it is left alone after two tries, or it is made the
/// framework's and deleted again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Gone,
    Spared,
    Wait,
    Stuck,
    Again,
}

/// A deletion at a census: `known`, the entity is the framework's own now; `gone`, the census
/// no longer finds it; `again`, it was deleted twice already; `due`, its check is due.
fn second_try(known: bool, gone: bool, again: bool, due: bool) -> Next {
    if gone {
        Next::Gone
    } else if known {
        Next::Spared
    } else if !due {
        Next::Wait
    } else if again {
        Next::Stuck
    } else {
        Next::Again
    }
}

/// Delete one of the game's own, and check at a later census that it went.
fn delete(game: &Game, streets: &mut Streets, handle: u32, guid: u128, now: Instant) {
    game.delete(guid);
    streets.deleting.insert(
        handle,
        Deleting {
            guid,
            since: now,
            again: false,
        },
    );
}

/// The deletions a second on: gone, or made the framework's and deleted again, or left alone.
/// One that is the framework's own by now (a stand-in or copy that was being made when it was
/// queued) is left alone.
fn check_deletions(
    game: &Game,
    streets: &mut Streets,
    census: &Census,
    framework: &Framework,
    now: Instant,
) {
    let before = streets.deletions;
    let mut deleting = std::mem::take(&mut streets.deleting);
    deleting.retain(|handle, one| {
        let found = census.find(*handle);
        let known = found.is_some_and(|found| framework.has(found));
        let due = now.saturating_duration_since(one.since) >= CHECK_DELETION;
        match second_try(known, found.is_none(), one.again, due) {
            Next::Gone => {
                if one.again {
                    streets.deletions.again += 1;
                } else {
                    streets.deletions.first += 1;
                }
                false
            }
            Next::Spared => {
                streets.deletions.spared += 1;
                tracing::info!(
                    "streets: an entity queued for deletion is the framework's own now, or near a stand-in or copy being made; left alone"
                );
                false
            }
            Next::Wait => true,
            Next::Stuck => {
                streets.deletions.stuck += 1;
                streets.stuck.insert(*handle);
                false
            }
            Next::Again => {
                let entity = handle_value(one.guid);
                game.run(
                    "SET_ENTITY_AS_MISSION_ENTITY",
                    &[entity, json!(true), json!(true)],
                );
                game.delete(one.guid);
                *one = Deleting {
                    since: now,
                    again: true,
                    ..*one
                };
                true
            }
        }
    });
    streets.deleting = deleting;
    let after = streets.deletions;
    if after.stuck != before.stuck
        || after.spared != before.spared
        || (after.again != before.again && after.again.is_power_of_two())
    {
        tracing::info!(
            "streets: deleted {} of the game's own at once, {} only once made the framework's, {} not at all (left alone), {} spared as the framework's own",
            after.first,
            after.again,
            after.stuck,
            after.spared
        );
    }
}

/// How this game's own `entity` (of `kind`) looks: a pedestrian's outfit
/// (`_GET_EQUIPPED_OUTFIT_FOR_PED`), a car's dirt (`GET_VEHICLE_DIRT_LEVEL`). What cannot be
/// read is left out.
fn appearance(game: &Game, kind: Kind, entity: &Value) -> Appearance {
    let one = std::slice::from_ref(entity);
    match kind {
        // The outfit is a hash: its 32 bits, however the native's int came back.
        Kind::Ped => Appearance {
            outfit: game
                .int("_GET_EQUIPPED_OUTFIT_FOR_PED", one)
                .map_or(0, |outfit| outfit as u32),
            dirt: None,
        },
        Kind::Vehicle => Appearance {
            outfit: 0,
            dirt: game.float("GET_VEHICLE_DIRT_LEVEL", one),
        },
        Kind::Object => Appearance::default(),
    }
    .checked()
}

/// Once a frame: each copy of the streets' own is given the appearance the server has for it,
/// once per copy; what is not known yet is asked about (the request to send, if any). What
/// the views no longer list is forgotten.
fn dress(
    game: &Game,
    dressing: &mut Dressing,
    listed: &BTreeMap<EntityId, &entity::Shared>,
    now: Instant,
) -> Option<ToServer> {
    let street = |id: &EntityId| listed.get(id).is_some_and(|shared| shared.street);
    dressing.known.retain(|id, _| street(id));
    dressing.asked.retain(|id, _| street(id));
    dressing.dressed.retain(|id, _| street(id));
    let copies = crate::vehicles::copies()
        .into_iter()
        .map(|(id, guid, _)| (id, guid, Kind::Vehicle))
        .chain(
            crate::peds::copies()
                .into_iter()
                .map(|(id, guid, _)| (id, guid, Kind::Ped)),
        );
    let mut ask = Vec::new();
    for (id, guid, kind) in copies.filter(|(id, _, _)| street(id)) {
        if dressing.dressed.get(&id) == Some(&guid) {
            continue;
        }
        if let Some(appearance) = dressing.known.get(&id).copied() {
            put_on(game, dressing, kind, guid, appearance);
            dressing.dressed.insert(id, guid);
        } else if ask.len() < MAX_APPEARANCES
            && dressing
                .asked
                .get(&id)
                .is_none_or(|since| now.saturating_duration_since(*since) >= ASK_AGAIN)
        {
            dressing.asked.insert(id, now);
            ask.push(id.get());
        }
    }
    (!ask.is_empty()).then_some(ToServer::Appearance { entities: ask })
}

/// Give copy `guid` (of `kind`) `appearance`.
fn put_on(game: &Game, dressing: &mut Dressing, kind: Kind, guid: u128, appearance: Appearance) {
    let entity = handle_value(guid);
    match kind {
        Kind::Ped if appearance.outfit != 0 => {
            // The game takes only an outfit it knows, and says so.
            let worn = game.bool(
                "_SET_PRESET_OUTFIT_FOR_PED",
                &[entity, json!(appearance.outfit as i32)],
            );
            let (before_worn, before_refused) = (dressing.worn, dressing.refused);
            if worn {
                dressing.worn += 1;
            } else {
                dressing.refused += 1;
            }
            // Logged as the counts double: enough to tell in the game whether outfits carry.
            let doubled = |before: u32, after: u32| after != before && after.is_power_of_two();
            if doubled(before_worn, dressing.worn) || doubled(before_refused, dressing.refused) {
                tracing::info!(
                    "streets: {} outfits put on copies of the streets' pedestrians, {} the game refused",
                    dressing.worn,
                    dressing.refused
                );
            }
        }
        Kind::Vehicle => {
            if let Some(dirt) = appearance.dirt {
                game.run("SET_VEHICLE_DIRT_LEVEL", &[entity, json!(dirt)]);
            }
        }
        _ => {}
    }
}

/// One census's dealing with the game's population.
struct Look<'a> {
    game: &'a Game<'a>,
    streets: &'a mut Streets,
    census: &'a Census<'a>,
    known: &'a BTreeSet<u64>,
    /// Where the framework is making a stand-in or copy: nothing near is dealt with.
    making: &'a [[f32; 3]],
    /// The ambient population two censuses in a row found.
    agreed: &'a BTreeSet<u32>,
    reading: &'a Reading,
    now: Instant,
}

/// A car's occupant: its seat, its value and what the census found of it.
struct Occupant {
    seat: i8,
    guid: u128,
    found: pools::Found,
}

impl Look<'_> {
    /// Whether `found` is the game's ambient population and still to be dealt with.
    fn untouched(&self, found: &pools::Found) -> bool {
        pools::ambient(found.population)
            && self.agreed.contains(&found.handle)
            && !self.known.contains(&found.address)
            && !near_making(found.position, self.making)
            && !self.streets.own.contains_key(&found.handle)
            && !self.streets.deleting.contains_key(&found.handle)
            && !self.streets.stuck.contains(&found.handle)
            && !self
                .streets
                .proposed
                .values()
                .any(|own| own.handle == found.handle)
            && !self
                .streets
                .accepted
                .iter()
                .any(|(_, own)| own.handle == found.handle)
    }

    /// The census's own, nearest first.
    fn nearest(&self, census: &pools::Census) -> Vec<pools::Found> {
        let mut found: Vec<pools::Found> = census
            .found
            .iter()
            .filter(|found| self.untouched(found))
            .copied()
            .collect();
        let at = self.reading.position;
        found.sort_by(|a, b| distance(a.position, at).total_cmp(&distance(b.position, at)));
        found
    }

    /// The script value of `found`, and that it is no script's (`IS_ENTITY_A_MISSION_ENTITY`).
    fn value(&self, found: &pools::Found, kind: u8) -> Option<u128> {
        // SAFETY: from the features' tick, inside the framework's script scope on the game's
        // main thread; `found` is live (this census found it).
        let value =
            unsafe { romevi_game::hooks::entity_value(self.game.image(), found.address, kind) }?;
        let entity = handle_value(value);
        let script = self
            .game
            .bool("IS_ENTITY_A_MISSION_ENTITY", std::slice::from_ref(&entity))
            || (kind == pools::PED
                && self
                    .game
                    .bool("IS_PED_A_PLAYER", std::slice::from_ref(&entity)));
        (!script).then_some(value)
    }

    /// Everyone in a car, by seat: `None` when someone in it is not the game's ambient
    /// population (the player, a copy, a script's), and the car is left alone.
    fn occupants(&self, car: u128) -> Option<Vec<Occupant>> {
        let vehicle = handle_value(car);
        let passengers = self
            .game
            .int(
                "GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS",
                std::slice::from_ref(&vehicle),
            )
            .unwrap_or(0)
            .clamp(0, i64::from(MAX_SEAT));
        let mut occupants = Vec::new();
        for seat in DRIVER..passengers as i8 {
            let Some(ped) = self
                .game
                .entity("GET_PED_IN_VEHICLE_SEAT", &[vehicle.clone(), json!(seat)])
                .as_ref()
                .and_then(guid)
            else {
                continue;
            };
            // SAFETY: as in `value`.
            let address = unsafe { romevi_game::hooks::entity_address(self.game.image(), ped) }?;
            let found = *self.census.peds.at(address)?;
            if !pools::ambient(found.population)
                || self.known.contains(&address)
                || self
                    .game
                    .bool("IS_ENTITY_A_MISSION_ENTITY", &[handle_value(ped)])
                || self.game.bool("IS_PED_A_PLAYER", &[handle_value(ped)])
            {
                return None;
            }
            occupants.push(Occupant {
                seat,
                guid: ped,
                found,
            });
        }
        Some(occupants)
    }

    /// Leave one alone for a while: it cannot be proposed.
    fn keep(&mut self, handle: u32) {
        self.streets.own.insert(handle, self.now);
    }

    /// Propose what is in this game's cells and near; delete what is in another's.
    fn discover(&mut self) -> Vec<Ambient> {
        let mut proposals = Vec::new();
        for car in self.nearest(self.census.vehicles) {
            if proposals.len() >= MAX_STREET_PROPOSALS {
                break;
            }
            let mine = self
                .streets
                .cells
                .contains(&cell_of(car.position, self.streets.size));
            if mine && distance(car.position, self.reading.position) > REACH {
                continue;
            }
            let Some(value) = self.value(&car, pools::VEHICLE) else {
                self.keep(car.handle);
                continue;
            };
            let Some(occupants) = self.occupants(value) else {
                self.keep(car.handle);
                continue;
            };
            if !mine {
                // Another game populates it: its copies stand for this.
                for occupant in &occupants {
                    delete(
                        self.game,
                        self.streets,
                        occupant.found.handle,
                        occupant.guid,
                        self.now,
                    );
                }
                delete(self.game, self.streets, car.handle, value, self.now);
                continue;
            }
            if proposals.len() + 1 + occupants.len() > MAX_STREET_PROPOSALS {
                continue;
            }
            let Some(reference) = self.propose(&mut proposals, Kind::Vehicle, &car, value, None)
            else {
                self.keep(car.handle);
                continue;
            };
            for occupant in &occupants {
                self.propose(
                    &mut proposals,
                    Kind::Ped,
                    &occupant.found,
                    occupant.guid,
                    Some((reference, occupant.seat)),
                );
            }
        }
        for ped in self.nearest(self.census.peds) {
            if proposals.len() >= MAX_STREET_PROPOSALS {
                break;
            }
            let mine = self
                .streets
                .cells
                .contains(&cell_of(ped.position, self.streets.size));
            if mine && distance(ped.position, self.reading.position) > REACH {
                continue;
            }
            let Some(value) = self.value(&ped, pools::PED) else {
                self.keep(ped.handle);
                continue;
            };
            // A pedestrian in a car comes with the car, or not at all.
            if self.game.bool(
                "IS_PED_IN_ANY_VEHICLE",
                &[
                    handle_value(value),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            ) {
                self.keep(ped.handle);
                continue;
            }
            if !mine {
                delete(self.game, self.streets, ped.handle, value, self.now);
                continue;
            }
            if self
                .propose(&mut proposals, Kind::Ped, &ped, value, None)
                .is_none()
            {
                self.keep(ped.handle);
            }
        }
        proposals
    }

    /// Propose one: its reference, or none when its state cannot be read.
    fn propose(
        &mut self,
        proposals: &mut Vec<Ambient>,
        kind: Kind,
        found: &pools::Found,
        value: u128,
        seat: Option<(u32, i8)>,
    ) -> Option<u32> {
        let game = self.game;
        let entity = handle_value(value);
        let one = std::slice::from_ref(&entity);
        let model = game.int("GET_ENTITY_MODEL", one).unwrap_or(0) as u64;
        if model == 0 {
            return None;
        }
        let (position, rotation, velocity, engine, body, flags) = match kind {
            Kind::Vehicle => {
                let state = crate::vehicles::state(game, &entity, 0)?;
                let mut flags = state.flags;
                if crate::vehicles::parked(game, &entity, flags, state.velocity) {
                    flags |= status::PARKED;
                }
                (
                    state.position,
                    state.rotation,
                    state.velocity,
                    state.engine,
                    state.body,
                    flags,
                )
            }
            _ => (
                game.vector("GET_ENTITY_COORDS", &[entity.clone(), json!(true)])?,
                game.vector("GET_ENTITY_ROTATION", &[entity.clone(), json!(2)])
                    .unwrap_or_default(),
                game.vector("GET_ENTITY_SPEED_VECTOR", &[entity.clone(), json!(false)])
                    .unwrap_or_default(),
                game.int("GET_ENTITY_HEALTH", one).unwrap_or(200) as f32,
                0.0,
                0,
            ),
        };
        let appearance = appearance(game, kind, &entity);
        let streets = &mut *self.streets;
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
            flags,
            seat,
            appearance,
        });
        streets.proposed.insert(
            reference,
            Proposed {
                guid: value,
                handle: found.handle,
                kind,
                model,
                since: self.now,
            },
        );
        Some(reference)
    }

    /// A routing bucket without population: what the game's own population made goes, and
    /// only that. A car goes with its people, and not at all when someone in it is not the
    /// population's.
    fn sweep(&mut self) {
        for car in self.nearest(self.census.vehicles) {
            let Some(value) = self.value(&car, pools::VEHICLE) else {
                self.keep(car.handle);
                continue;
            };
            let Some(occupants) = self.occupants(value) else {
                self.keep(car.handle);
                continue;
            };
            for occupant in &occupants {
                delete(
                    self.game,
                    self.streets,
                    occupant.found.handle,
                    occupant.guid,
                    self.now,
                );
            }
            delete(self.game, self.streets, car.handle, value, self.now);
        }
        for ped in self.nearest(self.census.peds) {
            if self.streets.deleting.contains_key(&ped.handle) {
                continue;
            }
            let Some(value) = self.value(&ped, pools::PED) else {
                self.keep(ped.handle);
                continue;
            };
            // One in a car goes with it.
            if self.game.bool(
                "IS_PED_IN_ANY_VEHICLE",
                &[
                    handle_value(value),
                    json!(false),
                    json!(false),
                    json!(false),
                ],
            ) {
                self.keep(ped.handle);
                continue;
            }
            delete(self.game, self.streets, ped.handle, value, self.now);
        }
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
        if deletes(*code) {
            delete(game, streets, own.handle, own.guid, now);
        } else {
            streets.own.insert(own.handle, now);
        }
    }
    // Proposals never answered are let be.
    streets
        .proposed
        .retain(|_, own| now.saturating_duration_since(own.since) < LISTED_WITHIN * 5);
}

/// Whether a refusal's code means this game's own goes: a resource's refusal (4), the limits
/// (5), another game's cell (11), a double (12).
fn deletes(code: u32) -> bool {
    matches!(code, 4 | 5 | 11 | 12)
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

    fn found(handle: u32, population: u8) -> pools::Found {
        pools::Found {
            address: 0x10_0000 + u64::from(handle & 0xFF) * 0x400,
            handle,
            position: [0.0; 3],
            population,
        }
    }

    fn census(kind: u8, found: Vec<pools::Found>) -> pools::Census {
        pools::Census {
            kind,
            pool: pools::Pool {
                address: 0x1_0000,
                base: 0x10_0000,
                stride: 0x400,
                capacity: 64,
                used: found.len() as u32,
                words: 0x2_0000,
                live: 0xC000_0000,
            },
            marked: found.len() as u32,
            skipped: 0,
            found,
        }
    }

    #[test]
    fn only_the_game_s_ambient_population_is_dealt_with_and_what_went_is_forgotten() {
        let vehicles = census(pools::VEHICLE, vec![found(1, 4), found(2, 7)]);
        let peds = census(pools::PED, vec![found(3, 2), found(4, 0), found(5, 5)]);
        let census = Census {
            vehicles: &vehicles,
            peds: &peds,
        };
        let ambient: Vec<(Kind, u32)> = census
            .ambient()
            .map(|(kind, found)| (kind, found.handle))
            .collect();
        assert_eq!(
            ambient,
            [(Kind::Vehicle, 1), (Kind::Ped, 3), (Kind::Ped, 5)]
        );
        let now = Instant::now();
        let mut streets = Streets::default();
        let proposed = |handle| Proposed {
            guid: 0x55,
            handle,
            kind: Kind::Ped,
            model: 1,
            since: now,
        };
        streets.proposed.insert(1, proposed(3));
        streets.proposed.insert(2, proposed(9));
        streets
            .accepted
            .push((EntityId::new(1 << 20).unwrap(), proposed(8)));
        streets.own.insert(5, now);
        streets.own.insert(6, now);
        streets.stuck.insert(7);
        forget_gone(&mut streets, &census);
        assert_eq!(streets.proposed.keys().copied().collect::<Vec<_>>(), [1]);
        assert!(streets.accepted.is_empty());
        assert_eq!(streets.own.keys().copied().collect::<Vec<_>>(), [5]);
        assert!(streets.stuck.is_empty());
    }

    #[test]
    fn a_refusal_deletes_only_what_the_shared_streets_stand_for() {
        // A resource's refusal, the limits, another game's cell, a double.
        for code in [4, 5, 11, 12] {
            assert!(deletes(code), "{code}");
        }
        // Not in the world, too far, a seat, busy, a state: it stays this game's own.
        for code in [6, 7, 8, 9, 10] {
            assert!(!deletes(code), "{code}");
        }
    }

    #[test]
    fn another_bucket_forgets_the_old_one_s_streets() {
        let id = EntityId::new(1_048_576).unwrap();
        let mut streets = Streets {
            on: true,
            size: 128.0,
            ..Streets::default()
        };
        streets.own.insert(7, Instant::now());
        streets.seen.insert(7);
        streets.driving.insert(id, 2);
        streets.dealt.insert((id, 1));
        forget_bucket(&mut streets);
        assert!(streets.own.is_empty() && streets.driving.is_empty() && streets.dealt.is_empty());
        assert!(streets.seen.is_empty());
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
    fn appearances_are_read_as_they_can_be_used() {
        let base = 1u64 << 20;
        let looks = Event::new(
            APPEARANCE,
            vec![json!({"looks": [
                [base, 0xABCD, null],
                [base + 1, 0, 4.5],
                // Dirt past 15 is none; an id that is not one, or an outfit past 32 bits, is
                // left out.
                [base + 2, 0, 99.0],
                [7, 1, null],
                [base + 3, 1u64 << 40, null]
            ]})],
        )
        .unwrap();
        let id = |n: u64| EntityId::new(base + n).unwrap();
        assert_eq!(
            read(&looks),
            Some(Order::Appearance(vec![
                (
                    id(0),
                    Appearance {
                        outfit: 0xABCD,
                        dirt: None
                    }
                ),
                (
                    id(1),
                    Appearance {
                        outfit: 0,
                        dirt: Some(4.5)
                    }
                ),
                (id(2), Appearance::default()),
            ]))
        );
        // Another bucket's appearances are forgotten with it.
        let mut streets = Streets::default();
        streets.dressing.known.insert(id(0), Appearance::default());
        streets.dressing.dressed.insert(id(0), 5);
        forget_bucket(&mut streets);
        assert!(streets.dressing.known.is_empty() && streets.dressing.dressed.is_empty());
    }

    #[test]
    fn a_second_try_leaves_what_the_framework_owns_alone() {
        // Gone is gone, whatever else holds.
        assert_eq!(second_try(true, true, false, true), Next::Gone);
        assert_eq!(second_try(false, true, true, false), Next::Gone);
        // The framework's own by now: never deleted again, due or not, first try or second.
        for (again, due) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(second_try(true, false, again, due), Next::Spared);
        }
        assert_eq!(second_try(false, false, false, false), Next::Wait);
        assert_eq!(second_try(false, false, false, true), Next::Again);
        assert_eq!(second_try(false, false, true, true), Next::Stuck);
    }

    #[test]
    fn nothing_near_what_the_framework_makes_is_untouched() {
        let making = [[100.0, 100.0, 10.0]];
        // Within 5 m over the ground, whatever the height.
        assert!(near_making([103.0, 104.0, 11.2], &making));
        assert!(near_making([100.0, 100.0, -40.0], &making));
        assert!(!near_making([106.0, 100.0, 10.0], &making));
        assert!(!near_making([100.0, 100.0, 10.0], &[]));
        let known = BTreeSet::from([0x10_0400]);
        let framework = Framework {
            known: &known,
            making: &making,
        };
        let at = |handle: u32, position: [f32; 3]| pools::Found {
            position,
            ..found(handle, 2)
        };
        assert!(framework.has(&at(1, [0.0; 3])), "known by address");
        assert!(framework.has(&at(9, [101.0, 99.0, 10.0])), "near a making");
        assert!(!framework.has(&at(9, [0.0; 3])));
    }

    #[test]
    fn cells() {
        assert_eq!(cell_of([-1.0, 130.0, 0.0], 128.0), (-1, 1));
        assert_eq!(cell_of([0.0, -0.5, 0.0], 128.0), (0, -1));
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The streets' frame: answers taken up, the accepted adopted, and this game's population dealt
//! with at each census.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

use romevi_game::pools;
use romevi_session::PlayerId;
use romevi_session::entity::{self, EntityId, Kind};
use romevi_session::packet::ToServer;

use crate::game::census::Population;
use crate::game::local::Reading;
use crate::game::{Game, native};
use crate::platform::telemetry::{self, Entity, Record, decision};
use crate::world::registry;

use super::answers::{answered, dealt, drive};
use super::appearance::dress;
use super::cover;
use super::deletions::{check_deletions, delete};
use super::leaving::{Leaving, drain, leave};
use super::look::Look;
use super::orders::Order;
use super::state::{Proposed, STATE, Streets, distance, guid};

/// An accepted one the views do not list within this is let go.
pub(super) const LISTED_WITHIN: Duration = Duration::from_secs(2);

/// A refused one is not proposed again for this long.
pub(super) const KEEP_OWN: Duration = Duration::from_secs(30);

/// Nothing this near (over the ground) a stand-in or copy being made is swept or deleted: the
/// game may already have its entity, and it is not the framework's yet.
pub(super) const MAKING_REACH: f32 = 5.0;

/// Once a frame, before the copies are made: answers taken up, this game's population dealt
/// with when a census was taken (`population`), street drivers given their drive. `entities`
/// are the shared ones near the player. The registry says afterwards whether the player's
/// routing bucket has no population, and the population at the source has its rule.
pub(crate) fn tick(
    game: &Game,
    me: Option<PlayerId>,
    shown: bool,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
    population: Option<&Population>,
) {
    advance(game, me, shown, entities, reading, population);
    if let Ok(streets) = STATE.lock() {
        registry::write_streets_empty(streets.empty);
        if let Some(mode) = crate::platform::settings::population_at_source() {
            super::source::hand_over(mode, shown, &streets, Instant::now());
        }
    }
}

/// The frame's work of [`tick`], in its steps.
fn advance(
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
        reset(streets);
        if !shown {
            return;
        }
    }
    let now = Instant::now();
    take_orders(game, streets, now);
    let listed: BTreeMap<EntityId, &entity::Shared> =
        entities.iter().map(|shared| (shared.id, shared)).collect();
    adopt_accepted(game, streets, &listed, now);
    if let Some(ask) = dress(game, &mut streets.dressing, &listed, now) {
        streets.outgoing.push(ask);
    }
    drive(game, streets, me, entities, now);
    let (Some(reading), Some(population)) = (reading, population) else {
        return;
    };
    if streets.on {
        dealt(game, streets, reading, &listed);
    }
    deal_with_population(game, streets, (reading, population, &listed), now);
}

/// The streets are this game's own again: everything kept goes, the orders not taken yet too
/// when the session ended.
pub(super) fn reset(streets: &mut Streets) {
    let orders = std::mem::take(&mut streets.orders);
    *streets = Streets {
        orders: if streets.reset {
            VecDeque::new()
        } else {
            orders
        },
        plates: streets.plates,
        ..Streets::default()
    };
}

/// The server's word taken up: the cells given, the answers carried out, the appearances known.
fn take_orders(game: &Game, streets: &mut Streets, now: Instant) {
    while let Some(order) = streets.orders.pop_front() {
        match order {
            Order::Cells {
                on,
                empty,
                size,
                cells,
                clear,
            } => {
                telemetry::record(Record::Decision {
                    decision: decision::STREET_CELLS,
                    entity: Entity::None,
                    weapon: 0,
                    value: cells.len() as f32,
                    code: u32::from(on),
                });
                (streets.on, streets.empty, streets.size, streets.cells) = (on, empty, size, cells);
                streets.clear = clear;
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
}

/// Accepted ones become copies once listed; those never listed go.
fn adopt_accepted(
    game: &Game,
    streets: &mut Streets,
    listed: &BTreeMap<EntityId, &entity::Shared>,
    now: Instant,
) {
    let mut waiting = Vec::new();
    for (id, own) in std::mem::take(&mut streets.accepted) {
        if listed.contains_key(&id) {
            // This game's own looks as it did.
            streets.dressing.dressed.insert(id, own.guid);
            if own.kind == Kind::Vehicle {
                streets.cyclists.of_this_game(id);
            }
            match own.kind {
                Kind::Vehicle => crate::world::vehicles::adopt(game, id, own.guid, own.model),
                _ => crate::world::peds::adopt(game, id, own.guid, own.model),
            };
        } else if now.saturating_duration_since(own.since) > LISTED_WITHIN {
            never_listed(game, streets, own, now);
        } else {
            waiting.push((id, own));
        }
    }
    streets.accepted = waiting;
}

/// An accepted one the views never listed goes: a car queued (`super::leaving`), a pedestrian
/// at once.
fn never_listed(game: &Game, streets: &mut Streets, own: Proposed, now: Instant) {
    if own.kind == Kind::Vehicle {
        let leaving = Leaving::new(own.guid, Kind::Vehicle, now);
        leave(streets, own.handle, leaving);
    } else {
        delete(game, streets, own.handle, own.guid, now);
    }
}

/// This game's population dealt with at a census: what went forgotten, deletions checked, what
/// waits for a copy queued to go once one stands for it (`listed` are the shared entities near),
/// what two censuses in a row agree on deleted in a place kept clear (`super::clear`), proposed,
/// held, or swept away in an empty bucket, and the queue of what is to go dealt with
/// (`super::leaving`). Not shared, only the places kept clear are dealt with.
fn deal_with_population(
    game: &Game,
    streets: &mut Streets,
    (reading, population, listed): (&Reading, &Population, &BTreeMap<EntityId, &entity::Shared>),
    now: Instant,
) {
    // Nothing is done with a census that is not trusted (`crate::game::census` says why).
    let (Ok(vehicles), Ok(peds)) = (&population.vehicles, &population.peds) else {
        streets.seen.clear();
        return;
    };
    let shared = streets.on || streets.empty;
    if !shared {
        // Not shared: the game's own population is its own again, nothing waits to go, but
        // for the places kept clear.
        streets.clearing.clear();
        streets.leaving.clear();
        if streets.clear.is_empty() {
            streets.seen.clear();
            return;
        }
    }
    let census = Census { vehicles, peds };
    forget_gone(streets, &census);
    // What is the framework's, or near what it is making, is never deleted.
    let known = framework_known(game, reading);
    let making = making();
    let framework = Framework {
        known: &known,
        making: &making,
    };
    check_deletions(game, streets, &census, &framework, now);
    streets
        .own
        .retain(|_, since| now.saturating_duration_since(*since) < KEEP_OWN);
    if shared {
        let covered = cover::covered(cover::made_copies(listed), streets.size);
        let empty = streets.empty;
        cover::clear(streets, &census, &covered, (empty, now));
    }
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
    if !look.streets.clear.is_empty() {
        look.keep_clear();
    }
    if shared && look.streets.empty {
        look.sweep();
    } else if shared {
        let proposals = look.discover();
        if !proposals.is_empty() {
            streets.outgoing.push(ToServer::Street {
                entities: proposals,
            });
        }
    }
    drain(game, streets, (&census, &framework), reading.position, now);
}

/// Both pools of one census, trusted.
pub(super) struct Census<'a> {
    pub(super) vehicles: &'a pools::Census,
    pub(super) peds: &'a pools::Census,
}

impl Census<'_> {
    /// Whether the census found the entity whose pool handle is `handle`.
    pub(super) fn has(&self, handle: u32) -> bool {
        self.find(handle).is_some()
    }

    /// The entity whose pool handle is `handle`, if the census found it.
    pub(super) fn find(&self, handle: u32) -> Option<&pools::Found> {
        self.vehicles
            .by_handle(handle)
            .or_else(|| self.peds.by_handle(handle))
    }

    /// The game's ambient population it found, vehicles first.
    pub(super) fn ambient(&self) -> impl Iterator<Item = (Kind, &pools::Found)> {
        self.vehicles
            .found
            .iter()
            .map(|found| (Kind::Vehicle, found))
            .chain(self.peds.found.iter().map(|found| (Kind::Ped, found)))
            .filter(|(_, found)| pools::ambient(found.population))
    }
}

/// What the census no longer finds is forgotten.
pub(super) fn forget_gone(streets: &mut Streets, census: &Census) {
    streets.proposed.retain(|_, own| census.has(own.handle));
    streets.accepted.retain(|(_, own)| census.has(own.handle));
    streets.own.retain(|handle, _| census.has(*handle));
    streets.stuck.retain(|handle| census.has(*handle));
}

/// The addresses of what is never the streets': the player's ped, car and last car, the cars
/// the player kept, every copy of a shared vehicle or ped, other players' stand-ins.
pub(crate) fn framework_known(game: &Game, reading: &Reading) -> BTreeSet<u64> {
    let image = game.image();
    let mut values: Vec<u128> = Vec::new();
    values.extend(guid(&reading.ped));
    values.extend(reading.vehicle.as_ref().and_then(guid));
    values.extend(
        game.entity(native!("GET_PLAYERS_LAST_VEHICLE"), &[])
            .as_ref()
            .and_then(guid),
    );
    registry::read_in_place((), |copies| {
        values.extend(copies.kept_cars());
        values.extend(copies.vehicles().map(|(_, guid, _)| guid));
        values.extend(copies.peds().map(|(_, guid, _)| guid));
        values.extend(copies.stand_ins().map(|(_, guid)| guid));
    });
    values
        .into_iter()
        // SAFETY: from the features' tick, inside the framework's script scope on the game's
        // main thread (`Game::new`'s promise).
        .filter_map(|value| unsafe { romevi_game::hooks::entity_address(image, value) })
        .collect()
}

/// The places of the stand-ins and copies being made (`Body::making`).
pub(super) fn making() -> Vec<[f32; 3]> {
    registry::read_in_place(Vec::new(), |copies| copies.making().collect())
}

/// Whether `position` is within [`MAKING_REACH`] of a place where the framework makes
/// something.
pub(super) fn near_making(position: [f32; 3], making: &[[f32; 3]]) -> bool {
    making
        .iter()
        .any(|place| distance(*place, position) <= MAKING_REACH)
}

/// What is the framework's: the addresses [`framework_known`] gives, and the places it makes
/// something at.
pub(super) struct Framework<'a> {
    pub(super) known: &'a BTreeSet<u64>,
    pub(super) making: &'a [[f32; 3]],
}

impl Framework<'_> {
    pub(super) fn has(&self, found: &pools::Found) -> bool {
        self.known.contains(&found.address) || near_making(found.position, self.making)
    }
}

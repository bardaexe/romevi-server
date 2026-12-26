// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the hosted event's script made, shared as its game makes it: found at each census of the
//! game's pools, proposed to the server, and, once taken, reported like any entity this game
//! simulates while its script goes on moving it.
//!
//! An entity is the event's when `GET_ENTITY_SCRIPT` names its program. The game's ambient
//! population, the player, their car and every copy and stand-in of the framework are left alone,
//! but for copies of the streets' own the script took over: those are claimed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::pools::{self, Found, OBJECT, PED, VEHICLE};
use romevi_session::entity::{self, EntityId, Kind};
use romevi_session::packet::{Ambient, EventReport, MAX_EVENT_PROPOSALS, ToServer};
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};
use serde_json::json;

use crate::game::census::Population;
use crate::game::local::Reading;
use crate::game::motion::distance;
use crate::game::{Game, entity as handle, native};
use crate::world::objects;
use crate::world::peds;
use crate::world::registry;
use crate::world::streets;
use crate::world::vehicles;

use super::orders::STATE;
use super::shares::{Own, Shares};

/// What is shared is this near the player (the server takes up to 150 m).
const REACH: f32 = 140.0;
/// How often the things (objects) are looked at, and the shared copies for ones the script took
/// over: there are many, and they change little.
const LOOK_AROUND_EVERY: Duration = Duration::from_secs(1);
/// At most this many are asked about in one census, nearest first.
const ASKED_AT_ONCE: usize = 48;

/// What this module keeps between frames.
struct Sharing {
    /// The event it is for.
    event: Option<u32>,
    shares: Option<Shares>,
    looked: Option<Instant>,
    /// The things found when last looked.
    things: Vec<Found>,
}

static SHARING: Mutex<Sharing> = Mutex::new(Sharing {
    event: None,
    shares: None,
    looked: None,
    things: Vec::new(),
});

/// Forget what was shared: another server is joined.
pub(super) fn forget() {
    if let Ok(mut sharing) = SHARING.lock() {
        sharing.event = None;
        sharing.shares = None;
        sharing.looked = None;
        sharing.things.clear();
    }
}

/// Whether something is still kept of an event's sharing.
pub(super) fn kept() -> bool {
    SHARING
        .lock()
        .is_ok_and(|sharing| sharing.event.is_some() || sharing.shares.is_some())
}

/// One found in a pool, with what kind it is.
type Candidate = (u8, Found);

/// Once a frame, before the copies are made: the script's own marked as its (so the framework
/// leaves them to it), and at a census what it made or took over told to the server.
pub(crate) fn share(
    game: &Game,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
    reading: Option<&Reading>,
    population: Option<&Population>,
) {
    let Ok(mut sharing) = SHARING.lock() else {
        return;
    };
    let Some((event, program)) = hosted() else {
        if let Some(shares) = sharing.shares.take() {
            let (shared, refused) = shares.counts();
            tracing::info!(
                "world events: {shared} entities were shared at its end, {refused} refused"
            );
        }
        sharing.event = None;
        return;
    };
    let now = Instant::now();
    if sharing.event != Some(event) {
        sharing.event = Some(event);
        sharing.shares = None;
        sharing.looked = None;
    }
    let Sharing {
        shares,
        looked,
        things,
        ..
    } = &mut *sharing;
    let shares = shares.get_or_insert_default();
    answers(shares, event, now);
    leave_to_script(game, shares, me, entities);
    let (Some(reading), Some(population)) = (reading, population) else {
        return;
    };
    let look_around =
        looked.is_none_or(|at| now.saturating_duration_since(at) >= LOOK_AROUND_EVERY);
    if look_around {
        *looked = Some(now);
        *things = census_of(game, OBJECT);
    }
    let candidates = candidates(game, population, things, reading);
    let mut claims = Vec::new();
    if look_around {
        claims = taken_over(game, shares, program, now);
    }
    let entities = proposals(game, shares, program, &candidates, now);
    if !entities.is_empty() || !claims.is_empty() {
        send(EventReport::Share {
            event,
            entities,
            claims,
        });
    }
    let seats = seats(game, shares);
    if !seats.is_empty() {
        send(EventReport::Seats { event, seats });
    }
}

/// The event this game hosts, once the server took it, and its program.
fn hosted() -> Option<(u32, u32)> {
    let hosted = romevi_game::script::events::hosted().filter(|hosted| !hosted.leaving)?;
    let event = STATE.lock().ok()?.hosting.event()?;
    Some((event, hosted.program.hash))
}

fn send(report: EventReport) {
    if let Ok(mut state) = STATE.lock() {
        state.outgoing.push(ToServer::EventReport(report));
    }
}

/// The server's answers to what was proposed for `event`.
fn answers(shares: &mut Shares, event: u32, now: Instant) {
    let Ok(mut state) = STATE.lock() else {
        return;
    };
    for answer in std::mem::take(&mut state.answers) {
        if answer.event == event {
            shares.answered(&answer.accepted, &answer.refused, now);
        }
    }
}

/// What the views list of the event's and this game simulates is the script's to move: the
/// framework only reports it.
fn leave_to_script(
    game: &Game,
    shares: &Shares,
    me: Option<PlayerId>,
    entities: &[entity::Shared],
) {
    let own: BTreeMap<EntityId, &Own> = shares.shared().collect();
    let ours = |shared: &&entity::Shared| shared.event && me.is_some() && shared.simulator == me;
    for shared in entities.iter().filter(ours) {
        let copy = match shared.kind {
            Kind::Ped => registry::ped(shared.id),
            Kind::Vehicle => registry::vehicle(shared.id),
            Kind::Object => registry::object(shared.id),
        };
        let Some(guid) = own.get(&shared.id).map(|own| own.guid).or(copy) else {
            continue;
        };
        if !game.valid(guid) {
            continue;
        }
        match shared.kind {
            Kind::Ped => peds::leave_to_script(game, shared, guid),
            Kind::Vehicle => vehicles::leave_to_script(game, shared, guid),
            Kind::Object => objects::leave_to_script(game, shared, guid),
        }
        streets::looks_as_it_does(shared.id, guid);
    }
}

fn census_of(game: &Game, kind: u8) -> Vec<Found> {
    let image = game.image();
    let (table, _, _) = pools::places(image.base);
    pools::census(image, pools::slot_of(table, kind), kind)
        .map(|census| census.found)
        .unwrap_or_default()
}

/// What may be the script's: near the player, not the ambient population's, not the
/// framework's; nearest first.
fn candidates(
    game: &Game,
    population: &Population,
    things: &[Found],
    reading: &Reading,
) -> Vec<Candidate> {
    let known = streets::framework_known(game, reading);
    let made: BTreeSet<u64> = things_known(game);
    let of = |census: &Result<pools::Census, pools::Untrusted>, kind: u8| -> Vec<Candidate> {
        let found = census.as_ref().map(|census| census.found.as_slice());
        found
            .unwrap_or_default()
            .iter()
            .map(|found| (kind, *found))
            .collect()
    };
    let mut near = of(&population.vehicles, VEHICLE);
    near.extend(of(&population.peds, PED));
    near.extend(things.iter().map(|found| (OBJECT, *found)));
    near.retain(|(_, found)| {
        !pools::ambient(found.population)
            && !known.contains(&found.address)
            && !made.contains(&found.address)
            && distance(found.position, reading.position) <= REACH
    });
    near.sort_by(|(_, one), (_, other)| {
        distance(one.position, reading.position)
            .total_cmp(&distance(other.position, reading.position))
    });
    near
}

/// The addresses of the shared objects' copies.
fn things_known(game: &Game) -> BTreeSet<u64> {
    registry::objects()
        .into_iter()
        // SAFETY: from the frame tick, inside the framework's script scope on the game's main
        // thread.
        .filter_map(|(_, guid)| unsafe { romevi_game::hooks::entity_address(game.image(), guid) })
        .collect()
}

/// Whether the script of `program` owns the entity `guid`.
fn owned(game: &Game, guid: u128, program: u32) -> bool {
    game.int(native!("GET_ENTITY_SCRIPT"), &[handle(guid)])
        .is_some_and(|owner| owner as u32 == program)
}

/// Ask about what was not seen before, and propose what two censuses found the script to own.
fn proposals(
    game: &Game,
    shares: &mut Shares,
    program: u32,
    candidates: &[Candidate],
    now: Instant,
) -> Vec<Ambient> {
    // The script's own that are shared already are the framework's now: they stay known.
    let mut handles: BTreeSet<u32> = candidates.iter().map(|(_, found)| found.handle).collect();
    handles.extend(shares.live(|guid| game.valid(guid)));
    let unknown: BTreeSet<u32> = shares.census(&handles, now).into_iter().collect();
    let mut fresh = BTreeSet::new();
    let ask = candidates
        .iter()
        .filter(|(_, found)| unknown.contains(&found.handle))
        .take(ASKED_AT_ONCE);
    for (kind, found) in ask {
        // SAFETY: from the frame tick, inside the framework's script scope on the game's main
        // thread; `found` is live (this census found it).
        let value = unsafe { romevi_game::hooks::entity_value(game.image(), found.address, *kind) };
        match value.filter(|guid| owned(game, *guid, program)) {
            Some(guid) => {
                let model = game
                    .int(native!("GET_ENTITY_MODEL"), &[handle(guid)])
                    .unwrap_or(0) as u64;
                shares.found(found.handle, guid, kind_of(*kind), model);
                fresh.insert(found.handle);
            }
            None => shares.not_own(found.handle, now),
        }
    }
    let nearest: Vec<u32> = candidates.iter().map(|(_, found)| found.handle).collect();
    let mut due = shares.due(&nearest, &fresh, now);
    // A vehicle comes before the people in it.
    due.sort_by_key(|(_, own)| own.kind != Kind::Vehicle);
    let mut vehicles: BTreeMap<u128, u32> = BTreeMap::new();
    let mut proposals = Vec::new();
    for (handle, own) in due {
        let seat = (own.kind == Kind::Ped)
            .then(|| seat_of(game, own.guid))
            .flatten();
        let seat = seat.and_then(|(car, seat)| Some((*vehicles.get(&car)?, seat)));
        let reference = shares.proposed(handle, now);
        let plate = (own.kind == Kind::Vehicle && shares.plates(game.image())).then_some(handle);
        let who = (own.guid, plate);
        let described = streets::described(game, (own.kind, own.model), who, reference, seat);
        if let Some(proposal) = described {
            if own.kind == Kind::Vehicle {
                vehicles.insert(own.guid, reference);
            }
            proposals.push(proposal);
        }
    }
    proposals
}

fn kind_of(pool: u8) -> Kind {
    match pool {
        VEHICLE => Kind::Vehicle,
        PED => Kind::Ped,
        _ => Kind::Object,
    }
}

/// The copies of shared people and vehicles another game simulates that the script took over.
fn taken_over(game: &Game, shares: &mut Shares, program: u32, now: Instant) -> Vec<u32> {
    // Listed first: the game is asked about each only when the registry is free again.
    let copies: Vec<_> = registry::read_in_place(Vec::new(), |copies| {
        copies.vehicles().chain(copies.peds()).collect()
    });
    copies
        .into_iter()
        .filter(|(_, guid, simulating)| {
            !simulating && game.valid(*guid) && owned(game, *guid, program)
        })
        .filter(|(id, _, _)| shares.claim(*id, now))
        .map(|(id, _, _)| id.get())
        .take(MAX_EVENT_PROPOSALS)
        .collect()
}

/// The vehicle `ped` sits in, and its seat.
fn seat_of(game: &Game, ped: u128) -> Option<(u128, i8)> {
    let person = handle(ped);
    let inside = game.bool(
        native!("IS_PED_IN_ANY_VEHICLE"),
        &[person.clone(), json!(false), json!(false), json!(false)],
    );
    if !inside {
        return None;
    }
    let car = game.entity(
        native!("GET_VEHICLE_PED_IS_USING"),
        &[person.clone(), json!(false)],
    )?;
    let seats = game
        .int(
            native!("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS"),
            std::slice::from_ref(&car),
        )
        .unwrap_or(0)
        .clamp(0, i64::from(MAX_SEAT));
    let seat = (DRIVER..seats as i8).find(|seat| {
        game.entity(
            native!("GET_PED_IN_VEHICLE_SEAT"),
            &[car.clone(), json!(seat)],
        )
        .and_then(|sitting| streets::guid_of(&sitting))
            == Some(ped)
    })?;
    Some((streets::guid_of(&car)?, seat))
}

/// Which of the event's shared people got into or out of a shared vehicle.
fn seats(game: &Game, shares: &mut Shares) -> Vec<(u32, u32, i8)> {
    let people: Vec<(EntityId, u128)> = shares
        .shared()
        .filter(|(_, own)| own.kind == Kind::Ped)
        .map(|(id, own)| (id, own.guid))
        .collect();
    let mut changed = Vec::new();
    for (id, guid) in people {
        let seat = seat_of(game, guid);
        let shared = seat.and_then(|(car, seat)| Some((registry::vehicle_of(car)?, seat)));
        // One in a vehicle that is not shared yet is told once it is.
        if seat.is_some() && shared.is_none() {
            continue;
        }
        if changed.len() < MAX_EVENT_PROPOSALS && shares.seated(id, shared) {
            let (vehicle, seat) = shared.map_or((0, 0), |(vehicle, seat)| (vehicle.get(), seat));
            changed.push((id.get(), vehicle, seat));
        }
    }
    changed
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's proposals settled against the registry: what is accepted, what is refused and
//! why, and how the streets' own look.
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use romevi_session::entity::{
    Body, Detail, EntityId, Kind, PedDetail, Task, VehicleDetail, dirt_steps,
};
use romevi_session::packet::{Ambient, Appearance};
use romevi_session::plate::Plate;
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};

use super::{DRIVERLESS_SPEED, DUPLICATE, MAX_STREETS, REACH};
use crate::world::entities::limits::{Lane, Limits};
use crate::world::entities::{self, Origin, Refusal, Registry};

/// What one proposal came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Accepted(u32, EntityId),
    Refused(u32, Refusal),
}

/// Settle `player`'s proposal (at `at`, `None` when out of the world) against the registry:
/// vehicles first, then peds (seated in a vehicle of the proposal when they name one). A car
/// that moves with nobody of the proposal at its wheel is refused ([`Refusal::Driverless`]). What
/// is accepted is handed to `player`'s game.
pub(crate) fn settle(
    registry: &mut Registry,
    player: PlayerId,
    at: Option<[f32; 3]>,
    proposals: &[Ambient],
    limits: Limits,
    now: Instant,
) -> Vec<Answer> {
    let mut answers = Vec::new();
    let mut accepted: BTreeMap<u32, EntityId> = BTreeMap::new();
    let mut refused: BTreeMap<u32, Refusal> = BTreeMap::new();
    let mut ordered: Vec<&Ambient> = proposals.iter().collect();
    ordered.sort_by_key(|p| p.kind != Kind::Vehicle.code());
    let driven: BTreeSet<u32> = proposals
        .iter()
        .filter_map(|p| p.seat.filter(|(_, seat)| *seat == DRIVER))
        .map(|(car, _)| car)
        .collect();
    for proposal in ordered {
        // Someone in a car that was refused is refused as it was: it goes, or stays, with it.
        let theirs = proposal
            .seat
            .and_then(|(car, _)| refused.get(&car))
            .copied();
        let outcome = match theirs {
            Some(code) => Err(code),
            None if driverless(proposal, &driven) => Err(Refusal::Driverless),
            None => settle_one(registry, player, at, proposal, (limits, now), &accepted),
        };
        let answer = match outcome {
            Ok(id) => {
                accepted.insert(proposal.reference, id);
                Answer::Accepted(proposal.reference, id)
            }
            Err(code) => {
                refused.insert(proposal.reference, code);
                Answer::Refused(proposal.reference, code)
            }
        };
        answers.push(answer);
    }
    answers
}

/// Settle one proposal: checked against the player's place, cell and routing bucket, its seat,
/// its doubles and the limits, then made an entity and handed to the player's game.
fn settle_one(
    registry: &mut Registry,
    player: PlayerId,
    at: Option<[f32; 3]>,
    proposal: &Ambient,
    (limits, now): (Limits, Instant),
    accepted: &BTreeMap<u32, EntityId>,
) -> Result<EntityId, Refusal> {
    let at = at.ok_or(Refusal::Absent)?;
    // The player's routing bucket: its cells, its entities; nothing in `strict` lockdown.
    let bucket = registry.routing.bucket_of(player);
    if !registry.routing.lockdown(bucket).streets() {
        return Err(Refusal::Resource);
    }
    let (kind, body) = proposed(proposal)?;
    let lane = Lane::of(kind, body.flags).ok_or(Refusal::State)?;
    if entities::distance(at, body.position) > REACH {
        return Err(Refusal::TooFar);
    }
    let cell = entities::cell_of(body.position);
    if registry.streets.populator(bucket, cell) != Some(player) {
        return Err(Refusal::NotYours);
    }
    let seat = seat_in(kind, proposal, accepted)?;
    // A ped in a car stands where the car is: only one on foot can be another's double.
    if seat.is_none() && doubled(registry, kind, bucket, body.position) {
        return Err(Refusal::Duplicate);
    }
    if full(
        registry,
        player,
        (lane, bucket, cell),
        seat.is_some(),
        limits,
    ) {
        return Err(Refusal::Limit);
    }
    let appearance = appearance_of(kind, proposal.appearance.clone());
    let detail = street_detail(kind, seat.is_some(), &appearance);
    let id = registry.create_with(kind, proposal.model, &body, Origin::Street(player), detail)?;
    if let Some(entity) = registry.get_mut(id) {
        entity.appearance = appearance;
    }
    registry.hand(id, Some(player));
    if let Some((vehicle, seat)) = seat
        && let Err(code) = registry.sit_ped(id, vehicle, seat, now)
    {
        registry.remove(id);
        return Err(code);
    }
    Ok(id)
}

/// A proposal's kind (a ped or a vehicle) and body, when they are one.
fn proposed(proposal: &Ambient) -> Result<(Kind, Body), Refusal> {
    let kind = Kind::from_code(proposal.kind)
        .filter(|kind| *kind != Kind::Object)
        .ok_or(Refusal::State)?;
    let body = Body {
        position: proposal.position,
        rotation: proposal.rotation,
        velocity: proposal.velocity,
        engine: proposal.engine,
        body: proposal.body,
        flags: proposal.flags,
        doors: 0,
        inputs: Default::default(),
    };
    if proposal.model == 0 || !body.valid() {
        return Err(Refusal::State);
    }
    Ok((kind, body))
}

/// The seat a proposed ped takes, in a vehicle of the same proposal already `accepted`.
fn seat_in(
    kind: Kind,
    proposal: &Ambient,
    accepted: &BTreeMap<u32, EntityId>,
) -> Result<Option<(EntityId, i8)>, Refusal> {
    match proposal.seat {
        Some((vehicle, seat)) if kind == Kind::Ped => {
            if !(DRIVER..=MAX_SEAT).contains(&seat) {
                return Err(Refusal::Seat);
            }
            Ok(Some((*accepted.get(&vehicle).ok_or(Refusal::Seat)?, seat)))
        }
        Some(_) => Err(Refusal::State),
        None => Ok(None),
    }
}

/// Whether another of `kind` in `bucket`, in no seat, is within [`DUPLICATE`] of `position`.
fn doubled(registry: &Registry, kind: Kind, bucket: u32, position: [f32; 3]) -> bool {
    registry.near(position, DUPLICATE).any(|other| {
        other.kind == kind
            && other.bucket == bucket
            && registry.seat_of(entities::holder(other.id)).is_none()
            && entities::distance(other.position(), position) <= DUPLICATE
    })
}

/// Whether `proposal` is a car that moves with nobody at its wheel: a vehicle proposed faster than
/// [`DRIVERLESS_SPEED`] that no ped of the proposal (`driven`, the cars a ped drives) drives.
fn driverless(proposal: &Ambient, driven: &BTreeSet<u32>) -> bool {
    let [x, y, z] = proposal.velocity;
    proposal.kind == Kind::Vehicle.code()
        && !driven.contains(&proposal.reference)
        && (x * x + y * y + z * z).sqrt() > DRIVERLESS_SPEED
}

/// Whether one more of `lane` passes the limits: pedestrians, cars that drive and parked cars
/// each have their own. Someone in a car (`seated`) is counted with the car: a cell's and a
/// game's pedestrians are those on foot. Everything counts against the server's limit.
fn full(
    registry: &Registry,
    player: PlayerId,
    (lane, bucket, cell): (Lane, u32, (i32, i32)),
    seated: bool,
    limits: Limits,
) -> bool {
    let (per_cell, per_player) = limits.of(lane);
    let counts = |e: &entities::Entity| {
        e.ambient()
            && e.lane() == Some(lane)
            && (e.kind != Kind::Ped || registry.seat_of(entities::holder(e.id)).is_none())
    };
    let in_cell = registry
        .in_cell(cell)
        .filter(|e| e.bucket == bucket && counts(e))
        .count();
    let simulated = registry
        .simulated_by(player)
        .into_iter()
        .filter_map(|id| registry.get(id))
        .filter(|e| counts(e))
        .count();
    let all = registry.all().filter(|e| e.ambient()).count();
    let counted = !seated && (in_cell >= per_cell || simulated >= per_player);
    counted || all >= MAX_STREETS
}

/// A pedestrian walks about; a driver is left to drive (its simulating game has it drive
/// about, and nothing is ordered). A car has the dirt its game proposed (`appearance`, checked).
fn street_detail(kind: Kind, seated: bool, appearance: &Appearance) -> Detail {
    match kind {
        Kind::Ped => Detail::Ped(PedDetail {
            task: if seated { Task::Stand } else { Task::Wander },
            ..PedDetail::default()
        }),
        Kind::Vehicle => Detail::vehicle(VehicleDetail {
            dirt: appearance.dirt.map(dirt_steps),
            plate: appearance
                .plate
                .as_deref()
                .and_then(|plate| Plate::new(plate).ok()),
            ..VehicleDetail::default()
        }),
        Kind::Object => Detail::None,
    }
}

/// What is kept of a proposal's appearance: what is one, and only what its kind has (an outfit
/// for a pedestrian, dirt and a plate for a car).
fn appearance_of(kind: Kind, proposed: Appearance) -> Appearance {
    let checked = proposed.checked();
    match kind {
        Kind::Ped => Appearance {
            dirt: None,
            plate: None,
            ..checked
        },
        Kind::Vehicle => Appearance {
            outfit: 0,
            ..checked
        },
        Kind::Object => Appearance::default(),
    }
}

/// How the streets' own among `ids` look, for a game in routing bucket `bucket`: an entry for
/// each of them in that bucket, `[id, outfit, dirt]` (0 and null for what is not known).
pub(crate) fn appearances(
    registry: &Registry,
    bucket: u32,
    ids: &[u32],
) -> Vec<(u32, u32, Option<f32>)> {
    ids.iter()
        .filter_map(|id| {
            let id = EntityId::new(u64::from(*id))?;
            let entity = registry.get(id)?;
            (matches!(entity.origin, Origin::Street(_)) && entity.bucket == bucket).then_some((
                id.get(),
                entity.appearance.outfit,
                entity.appearance.dirt,
            ))
        })
        .collect()
}

/// A game's proposals, while the resources are asked about them.
#[derive(Debug)]
pub(crate) struct Asked {
    pub player: PlayerId,
    pub connection: u64,
    pub proposals: Vec<Ambient>,
}

/// The references among `proposals` that go with `refused` ones: a car refused takes its
/// people with it, and a person refused in a car takes the car (and so its other people).
pub(crate) fn with_their_cars(proposals: &[Ambient], refused: &mut BTreeSet<u32>) {
    let cars: BTreeSet<u32> = proposals
        .iter()
        .filter_map(|p| p.seat.map(|(car, _)| (p.reference, car)))
        .filter(|(person, _)| refused.contains(person))
        .map(|(_, car)| car)
        .collect();
    refused.extend(cars);
    let people: Vec<u32> = proposals
        .iter()
        .filter(|p| p.seat.is_some_and(|(car, _)| refused.contains(&car)))
        .map(|p| p.reference)
        .collect();
    refused.extend(people);
}

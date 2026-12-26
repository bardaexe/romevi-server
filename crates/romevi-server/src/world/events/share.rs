// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a running event brings into the shared world: its people, vehicles and things, proposed
//! by its host's game as its script makes them, and the streets' own its script takes over.
use std::collections::BTreeMap;
use std::time::Instant;

use romevi_session::entity::{
    Body, Detail, EntityId, Kind, ObjectDetail, PedDetail, Role, Task, VehicleDetail, dirt_steps,
};
use romevi_session::packet::{Ambient, Appearance};
use romevi_session::plate::Plate;
use romevi_session::{DRIVER, MAX_SEAT, PlayerId};

use super::Running;
use super::accept::distance;
use crate::world::entities::{self, Entity, Happening, Origin, Refusal, Registry, Removal};

/// The entities of every event together: events never take the room of resources or the streets.
pub(crate) const MAX_EVENT_ENTITIES: usize = 512;
/// An entity of the same model this near is the same thing of the map's, which other games have
/// too.
const DUPLICATE: f32 = 2.0;
/// A ped gets in or out of a vehicle this near it.
const SEAT_REACH: f32 = 15.0;
/// How far from its host's player an entity may be, as the streets' proposals.
const REACH: f32 = entities::SIMULATE_RADIUS;

/// What came of a proposal: `(reference, entity)` and `(reference, code)`.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Shared {
    pub(crate) accepted: Vec<(u32, u32)>,
    pub(crate) refused: Vec<(u32, u32)>,
}

/// The entities of event `id`.
pub(crate) fn of(registry: &Registry, id: u32) -> impl Iterator<Item = &Entity> {
    registry
        .all()
        .filter(move |entity| entity.event() == Some(id))
}

/// Settle what the host of event `id` proposed, its player standing at `at`: vehicles first, then
/// people (in a vehicle of the proposal when they name one) and things. An event holds at most
/// `most`. What is accepted is simulated by the host's game while the event runs.
pub(crate) fn settle(
    registry: &mut Registry,
    (id, running): (u32, &Running),
    at: [f32; 3],
    proposals: &[Ambient],
    (most, now): (usize, Instant),
) -> Shared {
    let mut ordered: Vec<&Ambient> = proposals.iter().collect();
    ordered.sort_by_key(|proposal| proposal.kind != Kind::Vehicle.code());
    let mut vehicles: BTreeMap<u32, EntityId> = BTreeMap::new();
    let mut shared = Shared::default();
    for proposal in ordered {
        let event = Proposed {
            id,
            host: running.host,
            bucket: running.bucket,
            at,
            most,
            now,
        };
        match event.settle_one(registry, proposal, &vehicles) {
            Ok(entity) => {
                vehicles.insert(proposal.reference, entity);
                shared.accepted.push((proposal.reference, entity.get()));
            }
            Err(why) => shared.refused.push((proposal.reference, why as u32)),
        }
    }
    shared
}

/// The event one proposal is of, and what bounds it.
struct Proposed {
    id: u32,
    host: PlayerId,
    bucket: u32,
    at: [f32; 3],
    most: usize,
    now: Instant,
}

impl Proposed {
    fn settle_one(
        &self,
        registry: &mut Registry,
        proposal: &Ambient,
        vehicles: &BTreeMap<u32, EntityId>,
    ) -> Result<EntityId, Refusal> {
        let (kind, body) = proposed(proposal)?;
        if distance(self.at, body.position) > REACH {
            return Err(Refusal::TooFar);
        }
        let seat = seat_in(kind, proposal, vehicles)?;
        if self.doubled(registry, kind, proposal.model, body.position) {
            return Err(Refusal::Duplicate);
        }
        let all = registry
            .all()
            .filter(|entity| entity.event().is_some())
            .count();
        if of(registry, self.id).count() >= self.most || all >= MAX_EVENT_ENTITIES {
            return Err(Refusal::Limit);
        }
        let appearance = proposal.appearance.clone().checked();
        let detail = match kind {
            Kind::Vehicle => as_proposed(&appearance),
            // Its script says what it does; the server gives it no task while the event runs.
            Kind::Ped => Detail::Ped(PedDetail::default()),
            Kind::Object => Detail::Object(ObjectDetail::new(Role::Prop, 0)),
        };
        let origin = Origin::Event {
            event: self.id,
            host: self.host,
        };
        let id = registry.create_with(kind, proposal.model, &body, origin, detail)?;
        if let Some(entity) = registry.get_mut(id) {
            entity.appearance = appearance;
        }
        registry.hand(id, Some(self.host));
        if let Some((vehicle, seat)) = seat
            && let Err(why) = registry.sit_ped(id, vehicle, seat, self.now)
        {
            registry.remove(id);
            return Err(why);
        }
        Ok(id)
    }

    /// Whether something of the same model that is not this event's stands there already.
    fn doubled(&self, registry: &Registry, kind: Kind, model: u64, at: [f32; 3]) -> bool {
        registry.near(at, DUPLICATE).any(|other| {
            other.kind == kind
                && other.model == model
                && other.bucket == self.bucket
                && other.event() != Some(self.id)
                && distance(other.position(), at) <= DUPLICATE
        })
    }
}

/// A vehicle's dirt and number plate, as its game has them.
fn as_proposed(appearance: &Appearance) -> Detail {
    let plate = appearance.plate.as_deref();
    Detail::vehicle(VehicleDetail {
        dirt: appearance.dirt.map(dirt_steps),
        plate: plate.and_then(|plate| Plate::new(plate).ok()),
        ..VehicleDetail::default()
    })
}

/// A proposal's kind and body, when they are one.
fn proposed(proposal: &Ambient) -> Result<(Kind, Body), Refusal> {
    let kind = Kind::from_code(proposal.kind).ok_or(Refusal::State)?;
    let thing = kind == Kind::Object;
    let body = Body {
        position: proposal.position,
        rotation: proposal.rotation,
        velocity: proposal.velocity,
        engine: if thing { 0.0 } else { proposal.engine },
        body: if thing { 0.0 } else { proposal.body },
        flags: if thing { 0 } else { proposal.flags },
        doors: 0,
        inputs: Default::default(),
    };
    if proposal.model == 0 || !body.valid() {
        return Err(Refusal::State);
    }
    Ok((kind, body))
}

/// The seat a proposed ped takes, in a vehicle of the same proposal already accepted.
fn seat_in(
    kind: Kind,
    proposal: &Ambient,
    vehicles: &BTreeMap<u32, EntityId>,
) -> Result<Option<(EntityId, i8)>, Refusal> {
    let Some((vehicle, seat)) = proposal.seat else {
        return Ok(None);
    };
    if kind != Kind::Ped {
        return Err(Refusal::State);
    }
    if !(DRIVER..=MAX_SEAT).contains(&seat) {
        return Err(Refusal::Seat);
    }
    let vehicle = vehicles.get(&vehicle).ok_or(Refusal::Seat)?;
    Ok(Some((*vehicle, seat)))
}

/// The script of event `id` took over `entity`, one of the streets' own near its host: it, and
/// who sits in it or what it sits in, are the event's now and simulated by its host. Nothing when
/// it is not the streets' own, or a player sits there.
pub(crate) fn claim(
    registry: &mut Registry,
    (id, running): (u32, &Running),
    at: [f32; 3],
    entity: EntityId,
) -> Vec<Happening> {
    let unit = registry.unit_of(entity);
    let ours = |id: &EntityId| {
        registry.get(*id).is_some_and(|entity| {
            entity.ambient()
                && entity.bucket == running.bucket
                && distance(entity.position(), at) <= REACH
                && entity
                    .seats
                    .values()
                    .all(|holder| entities::is_ped(*holder))
        })
    };
    if !unit.iter().all(ours) {
        return Vec::new();
    }
    let mut happenings = Vec::new();
    for member in unit {
        if let Some(entity) = registry.get_mut(member) {
            entity.origin = Origin::Event {
                event: id,
                host: running.host,
            };
        }
        happenings.extend(registry.hand(member, Some(running.host)));
    }
    happenings
}

/// Where the people of event `id` sit now, as its host's game has it: `(ped, vehicle, seat)`, the
/// vehicle 0 for one on foot. What is not the event's own person, or no shared vehicle near the
/// others, changes nothing.
pub(crate) fn seat(registry: &mut Registry, id: u32, seats: &[(u32, u32, i8)], now: Instant) {
    for (ped, vehicle, seat) in seats {
        let Some(ped) = EntityId::new(u64::from(*ped)) else {
            continue;
        };
        let own = registry
            .get(ped)
            .filter(|entity| entity.kind == Kind::Ped && entity.event() == Some(id));
        let Some(at) = own.map(Entity::position) else {
            continue;
        };
        match EntityId::new(u64::from(*vehicle)) {
            // A seat somebody has, or none there is, is refused: the ped stays where it was.
            Some(vehicle) => {
                let near = registry
                    .get(vehicle)
                    .is_some_and(|vehicle| distance(vehicle.position(), at) <= SEAT_REACH);
                if near {
                    let _ = registry.sit_ped(ped, vehicle, *seat, now);
                }
            }
            None => {
                registry.leave(entities::holder(ped));
            }
        }
    }
}

/// Event `id` is over: its people and vehicles join the streets where they stand, and its things
/// leave the world.
pub(crate) fn release(registry: &mut Registry, id: u32) -> Vec<Happening> {
    let mine: Vec<(EntityId, Kind)> = of(registry, id)
        .map(|entity| (entity.id, entity.kind))
        .collect();
    let mut happenings = Vec::new();
    for (entity, kind) in mine {
        if kind == Kind::Object {
            happenings.extend(registry.take_out(entity, Removal::Deleted));
            continue;
        }
        let on_foot = registry.seat_of(entities::holder(entity)).is_none();
        if let Some(entity) = registry.get_mut(entity) {
            entity.join_streets();
        }
        if kind == Kind::Ped && on_foot {
            let _ = registry.set_detail(entity, |detail| {
                if let Detail::Ped(ped) = detail {
                    ped.task = Task::Wander;
                    ped.task_number = ped.task_number.wrapping_add(1);
                }
            });
        }
    }
    happenings
}

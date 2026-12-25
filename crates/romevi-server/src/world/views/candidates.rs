// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a view may carry, taken under the world's lock.
use std::collections::BTreeSet;

use romevi_session::{
    PlayerId, Transform,
    entity::{EntityId, Kind, PackedEntity},
};

use super::{ENTITY_LEAVE_RADIUS, radii};
use crate::world::entities::{Registry, distance as between};
use crate::world::sight::loud;

/// An entity a view may carry, as the registry had it under the world's lock.
pub(crate) struct Candidate {
    pub(super) id: EntityId,
    pub(super) state: PackedEntity,
    pub(super) kind: Kind,
    /// From the viewer.
    pub(super) distance: f32,
    /// Where it is and how it moves (metres a second): what sight takes.
    pub(super) at: [f32; 3],
    pub(super) velocity: [f32; 3],
    /// How far it is heard now (a vehicle's engine, horn, siren or alarm), in metres.
    pub(super) loud: Option<f32>,
    /// The viewer's game simulates it or the viewer sits in it: in the view wherever it is.
    pub(super) mine: bool,
    pub(super) simulating: bool,
    pub(super) seated: bool,
}

impl Candidate {
    pub(crate) fn id(&self) -> EntityId {
        self.id
    }
}

/// What a view of `me` at `at` may carry of the registry: what `me`'s game simulates and where
/// `me` sits, then every entity within [`ENTITY_LEAVE_RADIUS`] (the view keeps those within its
/// radii); only those of `me`'s routing bucket (`world::buckets`). Taken under the world's lock;
/// the view is made from it after.
pub(crate) fn candidates(
    me: PlayerId,
    at: Option<Transform>,
    registry: &Registry,
) -> Vec<Candidate> {
    let Some(at) = at.map(Transform::position) else {
        return Vec::new();
    };
    let bucket = registry.routing.bucket_of(me);
    let mine: BTreeSet<EntityId> = registry
        .simulated_by(me)
        .into_iter()
        .chain(registry.seat_of(me).map(|(id, _)| id))
        .filter(|id| registry.get(*id).is_some_and(|e| e.bucket == bucket))
        .collect();
    let near = registry
        .near(at, ENTITY_LEAVE_RADIUS)
        .filter(|entity| entity.bucket == bucket && !mine.contains(&entity.id))
        .filter(|entity| {
            let distance = between(at, entity.position());
            distance <= radii(entity.kind).1
        });
    mine.iter()
        .filter_map(|id| registry.get(*id))
        .chain(near)
        .map(|entity| {
            let state = entity.packed();
            let velocity = state.body.velocity();
            Candidate {
                id: entity.id,
                velocity,
                loud: (entity.kind == Kind::Vehicle)
                    .then(|| {
                        let alarm = state.detail.vehicle_detail().alarm;
                        loud::vehicle(state.body.flags, alarm, velocity)
                    })
                    .flatten(),
                state,
                kind: entity.kind,
                distance: between(at, entity.position()),
                at: entity.position(),
                mine: mine.contains(&entity.id),
                simulating: entity.simulator == Some(me),
                seated: entity.seats.values().any(|p| *p == me),
            }
        })
        .collect()
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a vehicle stands at one of the game's gas stations with its player beside it: what a
//! fill-up at a pump needs.
use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use crate::world::World;
use crate::world::entities::Entity;
use crate::world::vehicles::stations::at_station;

/// The fastest a vehicle still counts as standing, in centimetres a second.
const STANDING: f32 = 100.0;
/// How near the vehicle its player is, in metres: at a pump, or at its wheel.
const BESIDE: f32 = 12.0;

/// Whether `vehicle` stands still at a gas station, not wrecked.
fn at_a_pump(vehicle: &Entity) -> bool {
    let [x, y, z] = vehicle.body.velocity.map(f32::from);
    !vehicle.dead() && x.hypot(y).hypot(z) <= STANDING && at_station(vehicle.position())
}

impl<L> World<L> {
    /// Whether vehicle `id` is at a pump with `player` beside it or in it.
    pub(super) fn beside_a_pump(&self, player: PlayerId, id: EntityId) -> bool {
        let Some(vehicle) = self.entities.get(id) else {
            return false;
        };
        let near = self.pose(player).is_some_and(|pose| {
            let (here, there) = (pose.position(), vehicle.position());
            let [x, y, z] = [0, 1, 2].map(|axis| here[axis] - there[axis]);
            x.hypot(y).hypot(z) <= BESIDE
        });
        near && at_a_pump(vehicle)
    }
}

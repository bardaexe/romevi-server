// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Everything fitted on each shared vehicle (`romevi_session::vehicle_parts`): what its simulating game
//! read on it last, and what resources changed since. Told to the games that said they can fit it, as
//! the vehicle comes into their view and when it changes; the `World` methods are
//! `world::rules::vehicles::parts`.
//!
//! The server does not know which slot each part takes (the game's catalog has over fifty thousand), so
//! a resource's change is kept beside the list, in order, until the simulating game has made it and read
//! the whole list again.
use std::collections::BTreeMap;

use romevi_session::Order;
use romevi_session::entity::EntityId;
use romevi_session::order::VehicleParts;
use romevi_session::vehicle_look::MAX_VEHICLE_LOOK_PARTS;
use romevi_session::vehicle_parts::{FittedReading, LIVERY_LAYERS, PartList, VehicleFitting};

/// The most vehicles one order carries: a full list and as many changes are under 8 KB of text, so an
/// order stays under a packet's limit.
const VEHICLES_PER_ORDER: usize = 32;

/// One vehicle's parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Fitted {
    revision: u32,
    preset: u32,
    /// As read last; empty while no game has.
    read: Vec<u32>,
    on: Vec<u32>,
    off: Vec<u32>,
    liveries: [u32; LIVERY_LAYERS],
}

/// What a resource changes on a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Change {
    /// 0 keeps the vehicle's.
    pub(crate) preset: u32,
    pub(crate) on: Vec<u32>,
    pub(crate) off: Vec<u32>,
}

/// What a reading brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    /// Not one to take: malformed, or from before a resource's last change.
    Refused,
    /// Taken: the vehicle had no list, or the reading has what a resource changed.
    Settled,
    /// Taken: something changed in the game itself. These went and these came.
    Changed { gone: Vec<u32>, new: Vec<u32> },
}

/// Every shared vehicle's parts, as far as known.
#[derive(Debug, Default)]
pub(crate) struct Parts {
    vehicles: BTreeMap<EntityId, Fitted>,
}

/// The orders that tell `vehicles`.
pub(crate) fn orders(vehicles: &[VehicleFitting]) -> Vec<Order> {
    vehicles
        .chunks(VEHICLES_PER_ORDER)
        .map(|some| {
            Order::VehicleParts(VehicleParts {
                vehicles: some.to_vec(),
            })
        })
        .collect()
}

/// `parts` without its oldest over the most one vehicle has.
fn newest(parts: &mut Vec<u32>) {
    let over = parts.len().saturating_sub(MAX_VEHICLE_LOOK_PARTS);
    parts.drain(..over);
}

impl Fitted {
    fn change(&mut self, change: &Change) {
        if change.preset != 0 && change.preset != self.preset {
            // Another version of the model brings a kit of its own: what was read is not on it.
            self.preset = change.preset;
            self.read.clear();
            self.liveries = [0; LIVERY_LAYERS];
        }
        for part in &change.off {
            // Given and not read back yet: the games may have fitted it already, so they are told to take it off.
            let given = self.on.contains(part);
            self.on.retain(|other| other != part);
            let there = given || self.read.is_empty() || self.read.contains(part);
            if there && !self.off.contains(part) {
                self.off.push(*part);
            }
        }
        // With nothing changed since the reading, a part it has is in its slot.
        let settled = self.on.is_empty() && self.off.is_empty();
        for part in &change.on {
            if settled && self.read.contains(part) {
                continue;
            }
            self.off.retain(|other| other != part);
            self.on.retain(|other| other != part);
            self.on.push(*part);
        }
        newest(&mut self.on);
        newest(&mut self.off);
        for livery in &mut self.liveries {
            if change.off.contains(livery) {
                *livery = 0;
            }
        }
    }

    fn told(&self, id: EntityId) -> VehicleFitting {
        VehicleFitting {
            entity: id.get(),
            revision: self.revision,
            preset: self.preset,
            fitted: PartList(self.read.clone()),
            on: self.on.clone(),
            off: self.off.clone(),
        }
    }
}

impl Parts {
    /// What a game is told of vehicle `id`; none while nothing is known of its parts.
    pub(crate) fn told(&self, id: EntityId) -> Option<VehicleFitting> {
        self.vehicles.get(&id).map(|fitted| fitted.told(id))
    }

    /// What a game is told of every vehicle.
    pub(crate) fn all(&self) -> Vec<VehicleFitting> {
        self.vehicles
            .iter()
            .map(|(id, fitted)| fitted.told(*id))
            .collect()
    }

    /// A resource changes vehicle `id`'s parts: whether that changed anything.
    pub(crate) fn change(&mut self, id: EntityId, change: &Change) -> bool {
        let fitted = self.vehicles.entry(id).or_default();
        let before = fitted.clone();
        fitted.change(change);
        if *fitted == before {
            return false;
        }
        fitted.revision = fitted.revision.wrapping_add(1);
        true
    }

    /// Vehicle `id`'s livery on `layer` is `part` now, 0 for none, by a resource's word.
    pub(crate) fn set_livery(&mut self, id: EntityId, layer: usize, part: u32) {
        if let Some(livery) = self
            .vehicles
            .get_mut(&id)
            .and_then(|fitted| fitted.liveries.get_mut(layer))
        {
            *livery = part;
        }
    }

    /// Vehicle `id`'s liveries by layer, 0 for none; none while none is known.
    pub(crate) fn liveries(&self, id: EntityId) -> Option<[u32; LIVERY_LAYERS]> {
        self.vehicles.get(&id).map(|fitted| fitted.liveries)
    }

    /// Vehicle `id`, just made, has all of these parts, as it was put away with them.
    pub(crate) fn restore(&mut self, id: EntityId, preset: u32, parts: Vec<u32>) {
        let fitted = Fitted {
            preset,
            read: parts,
            ..Fitted::default()
        };
        self.vehicles.insert(id, fitted);
    }

    /// The game that simulates vehicle `id` read its parts.
    pub(crate) fn read(&mut self, id: EntityId, reading: FittedReading) -> Read {
        let known = self.vehicles.get(&id);
        let revision = known.map_or(0, |fitted| fitted.revision);
        if !reading.check() || reading.revision != revision {
            return Read::Refused;
        }
        let mut parts = reading.parts.0;
        parts.sort_unstable();
        let missing = |from: &[u32], other: &[u32]| -> Vec<u32> {
            from.iter()
                .filter(|part| !other.contains(part))
                .copied()
                .collect()
        };
        let read = match known {
            Some(old) if !old.read.is_empty() && old.on.is_empty() && old.off.is_empty() => {
                Read::Changed {
                    gone: missing(&old.read, &parts),
                    new: missing(&parts, &old.read),
                }
            }
            _ => Read::Settled,
        };
        let fitted = Fitted {
            revision,
            preset: known.map_or(0, |fitted| fitted.preset),
            read: parts,
            liveries: reading.liveries,
            ..Fitted::default()
        };
        self.vehicles.insert(id, fitted);
        read
    }

    /// Everything on vehicle `id` as the server knows it: what was read, then what resources fitted
    /// since, which counts over an earlier part of its slot. None before the first reading.
    pub(crate) fn everything(&self, id: EntityId) -> Option<Vec<u32>> {
        let fitted = self.vehicles.get(&id).filter(|one| !one.read.is_empty())?;
        let kept = fitted
            .read
            .iter()
            .filter(|part| !fitted.off.contains(part) && !fitted.on.contains(part));
        Some(kept.chain(&fitted.on).copied().collect())
    }

    /// The vehicles that are gone, forgotten. A game forgets them with its copies.
    pub(crate) fn forget_gone(&mut self, alive: impl Fn(EntityId) -> bool) {
        self.vehicles.retain(|id, _| alive(*id));
    }
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whom it concerns that resources hold vehicles in place, keep them from harm or fasten
//! entities to something: the players who sit in them, and the player whose game simulates each.
//! It lasts until it is taken back, while who that is changes, so it is read anew each time.
use std::collections::BTreeMap;

use romevi_session::PlayerId;
use romevi_session::entity::{EntityId, Kind};
use romevi_session::handling::Handling;

use crate::world::World;

/// What resources made of the entities a player rides in or simulates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Held {
    /// One is held in place.
    pub(crate) frozen: bool,
    /// One takes no damage, or no fire.
    pub(crate) unharmed: bool,
    /// One is fastened to something, and goes where that goes.
    pub(crate) fastened: bool,
    /// One drives otherwise than its model: faster, slower, or with another grip.
    pub(crate) tuned: bool,
}

impl Held {
    fn any(self) -> bool {
        self.frozen || self.unharmed || self.fastened || self.tuned
    }
}

impl<L> World<L> {
    /// Every player concerned now, with what of it concerns them.
    pub(crate) fn held_for(&self) -> BTreeMap<PlayerId, Held> {
        let vehicles = self
            .entities
            .all()
            .filter(|entity| entity.kind == Kind::Vehicle);
        let kept = vehicles.map(|entity| {
            let state = entity.detail.vehicle_detail();
            let held = Held {
                frozen: state.frozen,
                unharmed: state.invincible || state.fireproof,
                fastened: false,
                tuned: state.handling != Handling::default(),
            };
            (entity, held)
        });
        let fastened = self.fastenings.all().into_iter().filter_map(|fastening| {
            let entity = self.entities.get(EntityId::new(fastening.subject)?)?;
            let held = Held {
                fastened: true,
                ..Held::default()
            };
            Some((entity, held))
        });
        let mut concerned: BTreeMap<PlayerId, Held> = BTreeMap::new();
        for (entity, held) in kept.chain(fastened).filter(|(_, held)| held.any()) {
            let riders = entity.seats.values().copied();
            // A ped rides by its entity's id.
            let players = riders
                .chain(entity.simulator)
                .filter(|id| EntityId::new(id.get()).is_none());
            for player in players {
                let all = concerned.entry(player).or_default();
                all.frozen |= held.frozen;
                all.unharmed |= held.unharmed;
                all.fastened |= held.fastened;
                all.tuned |= held.tuned;
            }
        }
        concerned
    }
}

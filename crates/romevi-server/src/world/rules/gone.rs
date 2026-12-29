// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What outlives its owner in a table of its own: the looks of vehicles and peds that are gone,
//! the sits of players who left. Forgotten at the next sync, and looked for only when something
//! went since the last time, so a sync costs the same however much resources have dressed.

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use crate::world::World;
use crate::world::decisions::Decisions;

/// What the world counted when the gone were last forgotten.
#[derive(Debug, Default)]
pub(crate) struct Forgotten {
    /// The entities taken out until then (`Registry::removed`).
    entities: u64,
    /// The roster then (`World::revision`: every player who left raised it).
    roster: u64,
    /// The walks over a table so far: what the tests count.
    #[cfg(test)]
    pub(crate) walks: usize,
}

impl<L> World<L> {
    /// Forgets the looks of entities that are gone and the sits of players who left, told to
    /// every game in `decisions`.
    pub(crate) fn forget_gone(&mut self, decisions: &mut Decisions) {
        let removed = self.entities.removed();
        if removed != self.forgotten.entities {
            self.forgotten.entities = removed;
            #[cfg(test)]
            {
                self.forgotten.walks += 1;
            }
            let entities = &self.entities;
            let here = |id: EntityId| entities.get(id).is_some();
            decisions
                .everyone
                .extend(self.vehicle_looks.forget_gone(here));
            self.vehicle_parts.forget_gone(here);
            decisions.everyone.extend(self.ped_looks.forget_gone(here));
        }
        if self.revision != self.forgotten.roster {
            self.forgotten.roster = self.revision;
            #[cfg(test)]
            {
                self.forgotten.walks += 1;
            }
            let players = &self.players;
            let here = |id: PlayerId| players.contains_key(&id);
            decisions.everyone.extend(self.sits.forget_gone(here));
        }
    }
}

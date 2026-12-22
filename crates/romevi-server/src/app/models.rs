// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The models of the games' own population: read when the world is opened, and kept as the
//! players' games show more (`crate::world::entities::known_models`).
use crate::app::Hub;

impl Hub {
    /// The world knows `models`, as its database has them.
    pub(crate) fn know_models(&self, models: &[(u64, String)]) {
        self.world(|world| {
            for (model, account) in models {
                world.known_models.see(*model, account);
            }
        });
    }

    /// Keep `models` in the world's database. A failed write is logged: the server still knows
    /// them until it stops.
    pub(crate) fn keep_models(&self, models: &[(u64, String)]) {
        if let Some(store) = self.known_models.get()
            && let Err(error) = store.keep(models)
        {
            warn!("server", "the streets' models could not be saved: {error}");
        }
    }

    /// `Vehicle.SetProposalAllowed(model, allowed)` from `resource`.
    pub(crate) fn set_proposal_allowed(&self, resource: &str, model: u64, allowed: bool) {
        self.world(|world| world.set_proposal_allowed(resource, Some((model, allowed))));
    }
}

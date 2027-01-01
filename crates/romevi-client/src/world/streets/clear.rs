// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The places resources keep clear of the game's own pedestrians (the order `streets`, its field
//! `clear`): each census, a pedestrian of the game's ambient population that stands on foot in
//! one is deleted, by the same proof and the same way as the sweep of an empty routing bucket.
//! The streets shared or not, in every routing bucket; never anyone in a vehicle, nor what is
//! the framework's, a script's or a player's.

use romevi_game::pools;
use romevi_session::order::ClearZone;
use serde_json::json;

use crate::game::native;

use super::deletions::delete;
use super::look::Look;
use super::state::handle_value;

/// Of `found`, what stands in one of `zones`.
pub(super) fn in_zones(found: Vec<pools::Found>, zones: &[ClearZone]) -> Vec<pools::Found> {
    found
        .into_iter()
        .filter(|found| zones.iter().any(|zone| zone.contains(found.position)))
        .collect()
}

impl Look<'_> {
    /// The game's own pedestrians two censuses agree on, on foot in a place kept clear, go.
    pub(super) fn keep_clear(&mut self) {
        let peds = in_zones(self.nearest(self.census.peds), &self.streets.clear);
        for ped in peds {
            self.delete_on_foot(&ped);
        }
    }

    /// Pedestrian `ped` of the game's population goes at once, when it is no script's or
    /// player's and on foot; one in a car is left for a while (it goes with the car, or not at
    /// all), as one that is a script's.
    pub(super) fn delete_on_foot(&mut self, ped: &pools::Found) {
        if self.streets.deleting.contains_key(&ped.handle) {
            return;
        }
        let Some(value) = self.value(ped, pools::PED) else {
            self.keep(ped.handle);
            return;
        };
        if self.game.bool(
            native!("IS_PED_IN_ANY_VEHICLE"),
            &[
                handle_value(value),
                json!(false),
                json!(false),
                json!(false),
            ],
        ) {
            self.keep(ped.handle);
            return;
        }
        delete(self.game, self.streets, ped.handle, value, self.now);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared vehicles, the hub's side (`world::vehicles` names the events and the pending
//! decisions, and the `World` methods in `world::rules::vehicles` decide): the entities'
//! lifetimes the owner sets, and the vehicles resources create (`resources`).
mod resources;
#[cfg(test)]
mod tests;

use std::time::Duration;

use crate::app::Hub;
use crate::world::entities;

impl Hub {
    /// A time the owner sets in seconds with convar `name` (0: for ever), `default` when not
    /// set.
    pub(crate) fn seconds(&self, name: &str, default: Duration) -> Option<Duration> {
        let set = self
            .convars
            .read()
            .ok()
            .and_then(|convars| convars.get(name)?.trim().parse::<u64>().ok());
        match set {
            Some(0) => None,
            Some(seconds) => Some(Duration::from_secs(seconds)),
            None => Some(default),
        }
    }

    /// How long an abandoned vehicle stays (`vehicle_abandon_seconds`, 600 when not set) and a
    /// dead ped (`ped_dead_remove_seconds`, 60); 0 for ever.
    pub(crate) fn lifetimes(&self) -> entities::Lifetimes {
        entities::Lifetimes {
            abandon: self.seconds("vehicle_abandon_seconds", entities::DEFAULT_ABANDON),
            dead: self.seconds("ped_dead_remove_seconds", entities::DEFAULT_DEAD),
            streets: self.street_limits(),
        }
    }
}

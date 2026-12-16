// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Peds that resources create, the hub's side (`world::peds` holds the relationship groups,
//! the damage rules and the events, and the `World` methods in `world::rules::peds` decide):
//! the resources' limits the owner sets.
use crate::app::Hub;
use crate::world::entities;
use crate::world::rules::peds::ResourceLimits;

impl Hub {
    /// How many entities, and peds, one resource may have in the world:
    /// `resource_entity_limit` and `resource_ped_limit`.
    pub(crate) fn resource_limits(&self) -> ResourceLimits {
        let read = |name: &str| {
            self.convars
                .read()
                .ok()
                .and_then(|convars| convars.get(name)?.trim().parse::<usize>().ok())
        };
        ResourceLimits {
            entities: read("resource_entity_limit").unwrap_or(entities::DEFAULT_RESOURCE_LIMIT),
            peds: read("resource_ped_limit").unwrap_or(entities::DEFAULT_RESOURCE_PEDS),
        }
    }
}

#[cfg(test)]
mod tests;

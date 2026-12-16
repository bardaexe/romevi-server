// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared streets, the hub's side (`world::streets` holds the cells and the settling, and the
//! `World` methods in `world::rules::streets` decide): how full the owner lets them be.
use crate::app::Hub;
use crate::world::entities::limits::Limits;
use crate::world::streets::{
    DEFAULT_CELL_PEDS, DEFAULT_CELL_VEHICLES, DEFAULT_PLAYER_PEDS, DEFAULT_PLAYER_VEHICLES,
};

impl Hub {
    /// How full the streets may be: the owner's limits, scaled by the population they set.
    pub(crate) fn street_limits(&self) -> Limits {
        let world = self.world_settings();
        let read = |name: &str, default: u16| {
            self.convars
                .read()
                .ok()
                .and_then(|convars| convars.get(name)?.trim().parse::<u16>().ok())
                .unwrap_or(default)
        };
        let scaled = |n: u16, by: f32| (f32::from(n) * by).round() as u16;
        Limits {
            cell_peds: scaled(read("street_cell_peds", DEFAULT_CELL_PEDS), world.crowd),
            cell_vehicles: scaled(
                read("street_cell_vehicles", DEFAULT_CELL_VEHICLES),
                world.traffic,
            ),
            player_peds: read("street_player_peds", DEFAULT_PLAYER_PEDS),
            player_vehicles: read("street_player_vehicles", DEFAULT_PLAYER_VEHICLES),
            closed: false,
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod load;

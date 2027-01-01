// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world's rules: [`crate::world::World`]'s methods, one file a subject. Each takes what a
//! game, a resource or the console asked and the time, changes the world, and returns what it
//! decided (`crate::world::decisions::Decisions`) for the server to carry out.
mod aim;
mod ammo;
#[cfg(test)]
mod ammo_tests;
pub(crate) mod blasts;
mod buckets;
mod carries;
#[cfg(test)]
mod condition_tests;
mod counts;
pub(crate) mod events;
#[cfg(test)]
mod events_share_tests;
#[cfg(test)]
mod events_tests;
mod fastened_entities;
#[cfg(test)]
mod fastened_entities_tests;
mod fastenings;
mod fights;
mod findings;
mod gone;
mod happenings;
pub(crate) mod harm;
mod held;
mod lost;
mod map_objects;
mod models;
#[cfg(test)]
mod models_tests;
mod objects;
mod ped_fights;
#[cfg(test)]
mod ped_fights_tests;
mod ped_looks;
#[cfg(test)]
mod ped_tasks_tests;
pub(crate) mod peds;
#[cfg(test)]
mod peds_tests;
mod respawns;
#[cfg(test)]
mod respawns_tests;
mod riders;
#[cfg(test)]
mod riders_tests;
mod seats;
mod shots;
#[cfg(test)]
mod shots_tests;
pub(crate) mod sight;
mod sits;
mod spared;
mod spectators;
#[cfg(test)]
mod spectators_tests;
pub(crate) mod street_clear;
#[cfg(test)]
mod street_clear_tests;
pub(crate) mod streets;
#[cfg(test)]
mod sync_tests;
pub(crate) mod systems;
mod unlocks;
pub(crate) mod vehicles;

pub(crate) use gone::Forgotten;
pub(crate) use happenings::told;

#[cfg(test)]
mod aim_tests;
#[cfg(test)]
mod fastenings_tests;
#[cfg(test)]
mod held_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod weather_plan_tests;

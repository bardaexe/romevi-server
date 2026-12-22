// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world's rules: [`crate::world::World`]'s methods, one file a subject. Each takes what a
//! game, a resource or the console asked and the time, changes the world, and returns what it
//! decided (`crate::world::decisions::Decisions`) for the server to carry out.
pub(crate) mod blasts;
mod buckets;
mod carries;
#[cfg(test)]
mod condition_tests;
pub(crate) mod events;
#[cfg(test)]
mod events_share_tests;
#[cfg(test)]
mod events_tests;
mod fights;
mod happenings;
pub(crate) mod harm;
mod lost;
mod objects;
mod ped_looks;
pub(crate) mod peds;
mod riders;
#[cfg(test)]
mod riders_tests;
mod seats;
pub(crate) mod sight;
mod sits;
mod spectators;
#[cfg(test)]
mod spectators_tests;
pub(crate) mod streets;
pub(crate) mod systems;
mod vehicles;

pub(crate) use happenings::told;

#[cfg(test)]
mod tests;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's entities: their pools, the local player, making peds, vehicles and objects (and
//! how many the game still has to create), what it keeps of a person, a vehicle's number plate, tyre
//! grip and whether its model's bones are loaded, and the
//! weapons' attachment lists; a model's size and bones; the map's own objects and whether they are
//! broken or looted; what the map lays out to take; and the script pools whose handles natives
//! take.

pub mod fitted_parts;
pub mod map_objects;
pub mod model;
pub mod number_plate;
pub mod ped_records;
pub mod pending;
pub mod player;
pub mod pools;
pub mod script_pools;
pub mod spawn;
pub mod tyre_grip;
pub mod vehicle_bones;
pub mod weapons;
pub mod world_loot;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's entities: their pools, the local player, making peds, vehicles and objects (and
//! how many the game still has to create), and the weapons' attachment lists; and the script
//! pools whose handles natives take.

pub mod pending;
pub mod player;
pub mod pools;
pub mod script_pools;
pub mod spawn;
pub mod weapons;

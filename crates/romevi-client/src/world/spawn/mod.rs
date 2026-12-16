// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server orders this game to do with its own player: put them at their spawn
//! (`romevi:spawn`, answered with the spawn's token once done), move them (`romevi:teleport`),
//! and, for a resource that names the player where a ped is taken, give them a weapon
//! (`romevi:giveWeapon`) or armour (`romevi:armour`). The session thread reads the orders from
//! the server's events; the game's main thread carries them out with the game's natives, once
//! the game is in free roam in the server's world; the session thread sends the answers. No
//! resource script is involved on this side.
//!
//! The server's world settings (`romevi:world`, [`romevi_session::shared_world`]) are carried
//! out here too, every frame: its clock and weather, how full the streets are (the owner's
//! `population_crowd` and `population_traffic`, which replace the player's own density setting
//! on a server), and no police (the server keeps no wanted level).

mod environment;
mod orders;
mod tick;

#[cfg(test)]
mod tests;

pub(crate) use environment::environment;
pub(crate) use orders::{answers, clear, orders};
pub(crate) use tick::tick;

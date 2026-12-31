// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server orders this game to do with its own player: put them at their spawn
//! (the order `spawn`, answered with the spawn's token once done), move them (`teleport`: a far
//! one in stages, so the ground is loaded before they land),
//! and, for a resource that names the player where a ped is taken, give them a weapon
//! (`giveWeapon`) or armour (`armour`). The session thread reads the orders from the server's
//! push stream; the game's main thread carries them out with the game's natives, once
//! the game is in free roam in the server's world; the session thread sends the answers. No
//! resource script is involved on this side. The first spawn of a session arrives held until
//! its ground is loaded, under the join's loading screen or a fade ([`arrival`]);
//! that of a player who got their seat back never ends in mid-air ([`footing`]). The game's own respawn
//! after a death is held all the while ([`own_respawn`]).
//!
//! The server's world settings (the order `world`, [`romevi_session::shared_world`]) are carried
//! out here too, every frame: its clock and weather, how full the streets are (the owner's
//! `population_crowd` and `population_traffic`, which replace the player's own density setting
//! on a server), and the wanted level as the server's `police` switch says (off by default: the
//! server keeps no wanted level). A player who is arrested is let go after a few seconds
//! ([`arrest`]).

mod arrest;
mod arrival;
mod environment;
mod footing;
mod leave;
mod orders;
mod own_respawn;
pub(crate) mod parked;
mod police;
mod tick;
mod travel;
mod trip;
mod weather;

#[cfg(test)]
mod heading_tests;
#[cfg(test)]
mod tests;

pub(crate) use arrival::{came_back, landed, placed};
pub(crate) use environment::environment;
pub(crate) use leave::{holds, leave};
pub(crate) use orders::{answers, clear, held, orders};
pub(crate) use tick::tick;
use travel::whereabouts;

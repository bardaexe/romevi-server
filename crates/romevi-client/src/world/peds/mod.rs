// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared peds, this game's side (phase 4). Resources create them on the server
//! (`romevi-server` `npcs.rs`); the server decides who simulates each; this game shows, and for
//! the ones it simulates runs their tasks and reports.
//!
//! - **Copies.** Every shared ped the server's views list gets a copy here, made with the
//!   game's own ped creation. A copy this game does not simulate moves like a player's stand-in
//!   (`crate::game::motion::walk`): it walks, runs or sprints toward where the views have it
//!   (interpolated), with the gait its speed gives, and is put there only when far from it, dead
//!   or frozen. It cannot be hurt here (invincible, and with the hooks a stand-in of the policy);
//!   it dies when the server says so.
//! - **Simulation.** A ped this game simulates is the game's to move: it takes up the server's
//!   state on each new generation (place, health, armour), runs the task the server's detail
//!   names (each new task number once), says when a task that ends has ended (`ped.task`),
//!   and reports position, heading, speed, health and death with each sync. Its fights with
//!   players and shared peds go through the hooks' policy as claims (`crate::combat::hits`).
//! - **Detail.** Weapon, relationship group, maximum health, invincibility and freezing are the
//!   server's word, applied to every copy. A weapon is given with the game's own give task
//!   (`romevi_game::spawn`, `VI_GIVE_ITEM_TO_PED_ASYNC`), then selected.
//! - **Animations.** `PLAY_ENTITY_SCRIPTED_ANIM` with the block `romevi_game::spawn` lays out,
//!   once the dictionary is loaded; it ends when the game no longer runs it, or after its
//!   duration.
//! - **Tasks every game shows.** Cowering and animations run on every copy, not only on the one of
//!   the game that simulates the ped (`shown`). The other tasks move the ped, and the copies follow.
//! - **Skins.** A skin a resource gave a ped (the order `pedLooks`) dresses every game's copy of
//!   it, as other players' stand-ins are dressed in their looks (`skins`).
//! - **Falls and seats.** Only the game that simulates one says that it fell or left its vehicle; the
//!   server frees the seat, and the copies elsewhere lie down and get up with it (`falls`). A copy is
//!   never thrown off a bike by itself.
//! - **A resource's fall and fight style** (`fights`). A game that can make a ped fall says so
//!   (`ped.support`) to a server that announced it. The game that simulates the ped lets it fall for the
//!   time the server says (`knock_down`, its steps), and holds it again only once it stood a steady
//!   second; meanwhile its detail, seat and task wait, and the other games' copies lie down by its
//!   reports. A fight style is given to every copy, and to each ped made anew.
//! - **Relationship groups.** The server's table (the order `relationships`) is followed by a
//!   plan (`relations`) that `relate` runs: a group the game does not have is added
//!   (`ADD_RELATIONSHIP_GROUP`); before a feeling between two of the game's own groups is set
//!   (`SET_RELATIONSHIP_BETWEEN_GROUPS`), what the game had is read from a member of each here
//!   (`GET_RELATIONSHIP_BETWEEN_PEDS`), and the feeling waits until it can be. A feeling the
//!   table does not name any more is put back; on the session's end, or out of the server's
//!   world, everything is, after the copies went, and the groups this game added are removed
//!   (`REMOVE_RELATIONSHIP_GROUP`). Other players' stand-ins are in a group of their own
//!   (`crate::world::others`).

mod anew;
mod copies;
mod detail;
mod falls;
mod fights;
mod knock_down;
#[cfg(test)]
mod knock_down_tests;
mod leave;
mod lying;
mod orders;
mod records;
mod relate;
mod relations;
#[cfg(test)]
mod relations_tests;
mod riding;
mod scripted;
mod seen;
mod shown;
mod skins;
mod tasks;
mod tick;

#[cfg(test)]
mod tests;

pub(crate) use copies::{adopt, damaged, leave_to_script};
pub(crate) use leave::{holds, leave};
pub(crate) use orders::{clear, orders, reports, requests};
pub(crate) use tick::tick;

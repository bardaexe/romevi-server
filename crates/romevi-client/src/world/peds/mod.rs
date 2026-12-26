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
//! - **Skins.** A skin a resource gave a ped (the order `pedLooks`) dresses every game's copy of
//!   it, as other players' stand-ins are dressed in their looks (`skins`).
//! - **Fight style.** The style a resource gave a ped (its detail's `fight_style`) is given to
//!   every copy with `_SET_PED_BRAWLING_STYLE`, and `_RESET_PED_BRAWLING_STYLE` gives it its own
//!   back; each copy keeps what it was last given, so a style taken away during a hand-over is
//!   still given back.
//! - **Falls.** A new fall number in the detail lets every copy fall once for the fall's time
//!   (`falls`, its steps; `falls_game`, the game's side): it is let go, and held again only once
//!   it stood a steady second; meanwhile its detail, seat, task and walk wait. A copy new to
//!   this game never replays an old fall. This build has no checked way to make a ped go limp,
//!   so it tells the server it cannot (`ped.support`, once a session) and no fall reaches it.
//! - **Relationship groups.** The server's table (the order `relationships`) is applied with
//!   `ADD_RELATIONSHIP_GROUP` for each group, then `SET_RELATIONSHIP_BETWEEN_GROUPS`; every
//!   game puts other players' stand-ins in the game's `PLAYER` group.

mod copies;
mod detail;
mod falls;
mod falls_game;
mod leave;
mod orders;
mod riding;
mod skins;
mod tasks;
mod tick;

#[cfg(test)]
mod falls_tests;
#[cfg(test)]
mod tests;

pub(crate) use copies::{adopt, damaged};
pub(crate) use leave::{holds, leave};
pub(crate) use orders::{clear, orders, reports, requests};
pub(crate) use tick::tick;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared objects, this game's side (phase 4): props, doors and pickups resources create on the
//! server (`romevi-server` `props.rs`).
//!
//! - **Props.** Every shared prop the views list gets a copy here, made with the game's own
//!   object creation (`romevi_game::spawn`, a task polled each frame). A frozen one
//!   stays where the server has it; a physical one is the simulating game's to move, which
//!   reports it with each sync, and every other game puts its copy where the views have it.
//! - **Doors.** A door of the map: the resource names it by its model and
//!   position (or by the game's own hash for it); its lock, and how far the server holds it open,
//!   are applied here ([`held`]). The player opening one near them is recorded for telemetry.
//! - **Pickups.** A copy like a frozen prop, hidden while taken. The local player within
//!   [`tick::REACH`] of one, on foot and alive, claims it (`pickup.take`); the server answers
//!   with the order `pickup`, and what it gives is the resource's.

mod copies;
mod doors;
mod held;
mod leave;
mod orders;
mod tick;

#[cfg(test)]
mod held_tests;
#[cfg(test)]
mod tests;

pub(crate) use copies::{leave_to_script, locked_doors};
pub(crate) use leave::{holds, leave};
pub(crate) use orders::{clear, orders, reports, requests};
pub(crate) use tick::tick;

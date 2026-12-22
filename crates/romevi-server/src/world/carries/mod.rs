// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who carries whom: the rules behind `player:Carry` and `player:Drop`.
//!
//! - **What a carry needs.** Two different players, each in the world with a seat whose
//!   connection holds, both alive, in the same routing bucket, neither in a vehicle, within
//!   [`rules::REACH`] of each other, and neither already carrying or carried ([`Carries::admit`]).
//! - **What ends one.** A resource drops it, its resource stops, either player dies, leaves (or
//!   is taken out of the world), gets in a vehicle, moves to another bucket or is teleported, or
//!   the two drift more than [`rules::BREAK`] apart ([`Carries::broken`], which the world asks after
//!   each game's sync).
//! - **What every game is told.** The whole list of carries (`order::Carries`): when it changes,
//!   and when a game's push stream opens. Each game shows every pair whose two players it has:
//!   the carried body is given to the game's own carry on the carrier (`romevi-client`'s
//!   `world/others/carry.rs`).
//!
//! Pure rules: no clock, no sending. The world keeps them (`World::carries`) and its rules
//! (`crate::world::rules::carries`) read each player's facts and turn what these return into
//! orders and the resources' hooks (`Player.OnCarried`, `Player.OnCarryEnded`).

mod rules;
#[cfg(test)]
mod tests;

pub(crate) use rules::{Body, Carries, Carry, Ended, Party, Refused};

/// The event the resources hear when a carry starts: `[carrier, carried]`, player ids.
pub(crate) const CARRY_STARTED: &str = "romevi:carryStarted";
/// The event the resources hear when a carry ends: `[carrier, carried, reason]`, each player
/// as `{ id, name, account }` (either may have left) and the reason's word ([`Ended::word`]).
pub(crate) const CARRY_ENDED: &str = "romevi:carryEnded";

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The other players in this game: one stand-in ped each, made and removed as the server's views
//! list them (players near this one), moved toward where their own game put them.
//!
//! A stand-in is the framework's: a mission entity that ignores the world's events, keeps its
//! task, does not ragdoll and cannot be hurt by this game (`SET_ENTITY_INVINCIBLE`). Damage
//! reaches it only through the server's orders. Positions come interpolated
//! ([`romevi_session::remote`]); near its target a stand-in walks there with the gait its player
//! has, far from it (or in a vehicle) it is put there.
//!
//! Vehicles: a stand-in whose player sits in a shared vehicle (phase 2) sits in this game's copy
//! of it (`crate::world::vehicles`). In a vehicle that is not shared (one the server refused, or
//! while a proposal is pending) a stand-in that drives gets a private copy of its vehicle, put
//! where the driver's game has it each frame; one that rides along sits in the copy of a driver
//! within [`follow::PASSENGER_REACH`], or stands at its seat's place when there is none.
//!
//! A stand-in heals and reports itself: one whose ped (or car) leaves the game is noticed and
//! made again after [`stand_in::REMAKE_FRAMES`]; a new one is put where its player is once it
//! is made; it waits a moment for a sample that names its player's model before falling back to
//! the story player's, and follows its player's model when it changes. `framework.log` says
//! when one is removed, when it is gone and made again (each making has its number), and has a
//! check line for each 10 s after it is made and then once a minute ([`check::check_line`]).
//!
//! Each stand-in wears its player's look (the server's `looks`, [`look`]).

mod check;
mod follow;
pub(crate) mod look;
mod model;
mod stand_in;
mod tick;

#[cfg(test)]
mod tests;

pub(crate) use stand_in::kill;
pub(crate) use tick::{Seen, tick};

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's particle effects resources play (the `ParticleEffect` class): the server's rules.
//!
//! Effects come from the server alone: a game never shares one of its own, as some of the game's
//! effects start a real fire. A script never touches a game's handle.
//!
//! - **One-shots** play once at a place, in the games whose player is within [`REACH`] of it and
//!   in its routing bucket (any bucket when it names none), at the moment it is asked for.
//! - **Looped effects** run at a place or on a shared entity until they are stopped. The server
//!   keeps them; a game whose push stream is open is given each one as its player comes within
//!   [`REACH`] (`particlesPut`), so a player who arrives later sees the loops that run, and is
//!   told to drop it once the player is [`LEAVE`] away (`particlesStop`, at once). One on an
//!   entity is seen in its entity's bucket and goes when the entity does.
//! - A change of how a loop is drawn is put again to the games that run it. A loop stopped by its
//!   resource fades out, or goes at once when asked; a resource's loops fade out when it stops.
//! - At most [`MAX_PER_RESOURCE`] loops a resource and [`MAX_LOOPS`] on the server.
//!
//! Pure rules: the world comes through [`View`] and the time is an argument; the resource host
//! keeps the registry and carries out what it wants sent (`resources::particles`).

use std::time::Duration;

mod kinds;
mod registry;
mod upkeep;

#[cfg(test)]
mod tests;

pub(crate) use kinds::{LookChange, Loop, NewLoop, OneShot, Place, Problem, Seen, View};
pub(crate) use registry::Particles;

/// The most looped effects one resource runs.
pub(crate) const MAX_PER_RESOURCE: usize = 64;
/// The most looped effects on the server.
pub(crate) const MAX_LOOPS: usize = 256;
/// A game is given an effect when its player is this near it, in metres.
pub(crate) const REACH: f32 = 150.0;
/// ... and drops a looped one once its player is this far: a little past [`REACH`], so a player
/// on its edge does not see it start and stop.
pub(crate) const LEAVE: f32 = 175.0;
/// How often who is near which loop is looked at.
pub(crate) const MAINTAIN_EVERY: Duration = Duration::from_millis(500);
/// The farthest any coordinate of an effect may be from the map's middle, in metres.
const MAP: f32 = 100_000.0;
/// The farthest an effect's offset on an entity may be from its middle, in metres.
const OFFSET: f32 = 50.0;

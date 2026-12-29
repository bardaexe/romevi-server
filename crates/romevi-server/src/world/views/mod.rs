// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each player is sent of the others (protocol 15): the players and shared entities near
//! them, as packed binary deltas against the last view their game confirmed.
//!
//! Interest: a player is listed for a viewer once within [`ENTER_RADIUS`], and stays listed until
//! farther than [`LEAVE_RADIUS`], so a player at the edge does not appear and vanish with every
//! step. The players looked at are those the grid of cells finds near the viewer
//! ([`PlayerGrid`]), not every player of the server. And only what the viewer can see
//! (`crate::world::sight`, [`Viewer::see`]): what is hidden is left out before the view is made,
//! exactly as what is out of range. Entities have their own radii
//! ([`ENTITY_ENTER_RADIUS`], [`ENTITY_LEAVE_RADIUS`]) and are found through the registry's grid;
//! a viewer always hears of what its game simulates and where its player sits. The looks of
//! players and vehicles follow the view too ([`Scope`]). Each kind has its
//! own radii ([`radii`]): a prop is not worth sending from as far as a vehicle.
//!
//! Entities share a view's room: after the players, a view takes the entities that changed until
//! it would outgrow one datagram ([`datagram::CHUNK`]), those the viewer drives or simulates
//! first, then the nearest, each the nearer the longer it waited, so none waits for ever. Each
//! kind has a budget, a share of the room ([`budget`]) it fills first, so a crowd of props does
//! not hold vehicles back; room a kind leaves goes to the others. What did not fit goes in the
//! next views. An entity at rest is not sent at all, and the motion of one the viewer simulates
//! is not sent back to it.
//!
//! The world's lock is held only to take what a view may carry ([`candidates`]: the entities in
//! reach, packed, and the players' poses); the view is chosen and encoded after it is let go,
//! under the viewer's own lock, so the games' views are made side by side.

pub(crate) mod brisk;
mod budget;
mod candidates;
mod grid;
#[cfg(test)]
mod reference;
mod scope;
#[cfg(test)]
mod scope_tests;
mod seeing;
mod viewer;

pub(crate) use budget::{budget, radii};
pub(crate) use candidates::{Candidate, candidates};
pub(crate) use grid::PlayerGrid;
pub(crate) use scope::{Scope, cut_players};
pub(crate) use seeing::{Seen, body};
pub(crate) use viewer::{Header, Viewer};

/// A player this near a viewer enters their view.
pub(crate) const ENTER_RADIUS: f32 = 250.0;
/// A player in view leaves it when farther than this.
pub(crate) const LEAVE_RADIUS: f32 = 275.0;
/// An entity this near a viewer enters their view, and leaves it beyond the second.
pub(crate) const ENTITY_ENTER_RADIUS: f32 = 250.0;
pub(crate) const ENTITY_LEAVE_RADIUS: f32 = 275.0;
/// The room a view's entities have at least, however many players it lists.
pub(crate) const MIN_ENTITY_ROOM: usize = 192;

#[cfg(test)]
mod tests;

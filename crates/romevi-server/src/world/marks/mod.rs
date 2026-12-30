// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Blips and markers resources make (the `Blip` and `Marker` classes): the server's rules.
//!
//! The server holds every blip and marker; a game shows the ones the server gave it; the
//! framework in the game makes and removes the game's own. A script never touches a game's
//! handle, and nothing about blips or markers travels from a game to the server.
//!
//! - **Who sees one**: its audience (everyone, or a list of players) and its routing bucket (any,
//!   or one; a blip that follows a player or an entity is seen only in its target's bucket),
//!   among the games that are ready (their push stream opened). Each change works out who should
//!   see it and sends the difference (`blipPut` / `blipDrop`, `markerPut` / `markerDrop`); a
//!   game that gets ready again is given everything its player should see, after a
//!   `marksClear` when it was given some before.
//! - **Following blips** need no entity natives in the game: it moves the blip from its own
//!   copy of the target while it has one, and a game whose player is farther than [`MOVE_FAR`]
//!   from the target is sent where it is (`blipMove`) once it moved [`MOVE_STEP`], at most every
//!   [`MOVE_EVERY`]; a game farther than [`MOVE_DISTANT`] at most every
//!   [`MOVE_DISTANT_EVERY`], and once more with where it stopped. A game whose player's place
//!   the server does not have counts as far, not distant. A blip whose target left or was
//!   deleted goes with it.
//! - **Inside a marker** is judged here, from each player's position as the server has it,
//!   every [`MAINTAIN_EVERY`]: within the radius across, and from [`BELOW`] under the base to
//!   its top. A player inside stays inside until [`EDGE`] past it, so the edge does not flicker.
//!   Only a player who can see it, spawned and alive, is ever inside. The resource that made it
//!   hears `Marker.OnEntered` and `Marker.OnLeft` ([`Fired`]).
//! - A resource's blips and markers go when it stops: one `marksClear` to each game that had
//!   some, and no `Marker.OnLeft`.
//!
//! Pure rules: the world comes through [`View`] and the time is an argument; the resource host
//! keeps the registry and carries out what it wants sent (`resources::marks`).

use std::time::Duration;

mod colours;
mod kinds;
mod registry;
mod seeing;
mod upkeep;

#[cfg(test)]
mod tests;

pub(crate) use colours::{colour, colour_word};
pub(crate) use kinds::{
    Audience, Blip, BlipChange, Fired, Marker, MarkerChange, NewBlip, NewMarker, Problem, Seen,
    Shape, Target, View, place, range,
};
use kinds::{Where, distance, label};
pub(crate) use registry::Marks;

/// The most blips, and the most markers, one resource has.
pub(crate) const MAX_PER_RESOURCE: usize = 256;
/// The most blips on the server. A game holds 3,300 blips, its own among them (about ten in the
/// open world), so every blip of the server fits in each game with room to spare.
pub(crate) const MAX_BLIPS: usize = 1024;
/// The most markers on the server. A game draws at most 16 of the game's own markers at once:
/// the nearest its player sees.
pub(crate) const MAX_MARKERS: usize = 1024;
/// How often following blips and who is inside each marker are looked at.
pub(crate) const MAINTAIN_EVERY: Duration = Duration::from_millis(100);
/// A game whose player is farther than this from a blip's target is sent where it is.
pub(crate) const MOVE_FAR: f32 = 150.0;
/// ... once it moved this far since that game was last told,
pub(crate) const MOVE_STEP: f32 = 5.0;
/// ... and at most this often for one blip.
pub(crate) const MOVE_EVERY: Duration = Duration::from_secs(1);
/// A game whose player is farther than this from a blip's target, in metres, is told where it
/// is less often: on the big map a few seconds' move at this distance is a small step, and a
/// resource that gives every player a blip of every other player would otherwise send each game
/// every player's place each second.
pub(crate) const MOVE_DISTANT: f32 = 1000.0;
/// ... at most this often for one blip.
pub(crate) const MOVE_DISTANT_EVERY: Duration = Duration::from_secs(5);
/// A player inside a marker stays inside until this far past its edge, in metres.
pub(crate) const EDGE: f32 = 0.3;
/// A marker reaches this far under its base, in metres.
pub(crate) const BELOW: f32 = 0.5;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The other players in this game: one stand-in ped each, made and removed as the server's views
//! list them (players near this one), moved toward where their own game put them.
//!
//! A stand-in is the framework's: a mission entity that ignores the world's events, keeps its
//! task and cannot be hurt by this game (`SET_ENTITY_INVINCIBLE`). Damage reaches it only
//! through the server's orders, shown as hits (`crate::combat::fight`). Positions come
//! interpolated ([`romevi_session::remote`]); near its target a stand-in walks there with the gait
//! its player has, far from it (or in a vehicle) it is put there.
//!
//! A stand-in acts out what its player does ([`acts`], [`perform`]): the weapon in hand, a gun's
//! shots drawn toward the aim point ([`guns`]; no damage, never through the local player), melee
//! swings, jumps, climbs, reloads, crouching, and falling limp while its player is down. It does
//! not ragdoll until its player first falls; from then on it may, and while the game has it limp
//! it is never moved, seated or put (the game crashes when a limp ped's ragdoll is ended that
//! way). Once it is up again, it waits while the game has it getting up or falling off a ledge
//! its player did not, a bounded while, before it is walked after its player ([`waits`]).
//!
//! Vehicles: a stand-in whose player sits in a shared vehicle (phase 2) sits in this game's copy
//! of it (`crate::world::vehicles`). In a vehicle that is not shared (one the server refused, or
//! while a proposal is pending) a stand-in that drives gets a private copy of its vehicle, put
//! where the driver's game has it each frame; one that rides along sits in the copy of a driver
//! within [`follow::PASSENGER_REACH`], or stands at its seat's place when there is none.
//! No private copy is made where a shared vehicle stands: its driver waits to be listed in its seat.
//!
//! A stand-in heals and reports itself: one whose ped (or car) leaves the game is noticed and
//! made again after [`stand_in::REMAKE_FRAMES`]; a new one is put where its player is once it
//! is made; it waits a moment for a sample that names its player's model before falling back to
//! the story player's, and follows its player's model when it changes. It holds a phone as its
//! player holds theirs, the phone the server keeps for that player ([`phone`]). `framework.log` says
//! when one is removed, when it is gone and made again (each making has its number), and has a
//! check line for each 10 s after it is made and then once a minute ([`check::check_line`]).
//!
//! Each stand-in wears its player's look (the server's `looks`, [`look`], [`change`]).
//!
//! A stand-in whose player sits on a seat (the server's `sits`) plays the game's own scenario
//! there instead of following its player's place ([`sit`]).
//!
//! The player passes through the other players resources say ([`pass_through`]), and every
//! carry the server keeps is shown with the game's own carry ([`carry`]). A player a resource
//! fastened to something is attached to it here ([`fastened`]).
//!
//! Another player's car does not touch another player on foot here while the two are close
//! ([`crossings`]): this game shows each from a different moment of its own game, so they could
//! overlap here though they never touched there, and a stand-in knocked limp by that would be
//! left lying while its player walks on. A fall is still shown when the walker's own game
//! reports one.

mod acts;
pub(crate) mod carry;
mod change;
mod check;
mod crossings;
pub(crate) mod fastened;
mod follow;
mod guns;
mod leave;
pub(crate) mod look;
mod model;
pub(crate) mod pass_through;
mod perform;
pub(crate) mod phone;
pub(crate) mod sit;
mod stand_in;
mod tick;
mod waits;

#[cfg(test)]
mod acts_tests;
#[cfg(test)]
mod bench;
#[cfg(test)]
mod carry_tests;
#[cfg(test)]
mod crossings_tests;
#[cfg(test)]
mod sit_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod waits_tests;

pub(crate) use leave::{holds, leave};
pub(crate) use stand_in::kill;
pub(crate) use tick::{Seen, tick};

/// The server's orders about the other players: their looks, passing through them, carries,
/// fastenings and phones (their sits are read later in the frame's list, [`sit::orders`]).
pub(super) fn orders(received: &[romevi_session::Order]) {
    look::orders(received);
    pass_through::orders(received);
    carry::orders(received);
    fastened::orders(received);
    phone::orders(received);
}

/// The session ended: what [`orders`] took is forgotten.
pub(super) fn clear() {
    look::clear();
    pass_through::clear();
    carry::clear();
    fastened::clear();
    phone::clear();
}

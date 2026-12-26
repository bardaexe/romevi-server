// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own street events, this game's side. One player's game runs an event's script and
//! the server owns the event (`romevi-server` `world/events`).
//!
//! - The game's own chooser asks to start an event as it does in its story. The start hook lets
//!   one through only as the server said (`romevi_game::script::events`): the order `worldEvents`
//!   says whether this game may host now and which places are taken, the `features` which kinds
//!   are on ([`tick`]).
//! - Once one started, the server is told (`event.report`) and answers with `eventAnswer`: the
//!   event's id, or why not; then its script is told to leave ([`hosting`]).
//! - What the script makes is shared: its people, vehicles and things are found by their owner,
//!   proposed, and reported once the server took them ([`share`]). The script goes on moving
//!   them; the framework touches none of them while the event runs, so nothing changes in this
//!   game. The other games show copies, as of any shared entity.
//! - The script's end is told the same way; the server ends an event with `eventEnd`.
//! - Once a session the server is told whether this game can run events at all
//!   (`event.report` again): not when the start hook is not in, which is so on a build it does not
//!   know. Such a game hosts nothing and still shows the events other games run.

mod hosting;
mod orders;
mod share;
mod shares;
#[cfg(test)]
mod tests;
mod tick;
mod undo;

pub(crate) use orders::{clear, orders, requests};
pub(crate) use share::share;
pub(crate) use tick::tick;
pub(crate) use undo::{holds, leave};

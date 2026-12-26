// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game without the game: a headless player that takes a seat over the real protocol and
//! moves as a plan says (stands, walks a loop, replays a recorded path, or sits in a shared
//! vehicle), answering the server's spawns and seats as a game does. It has health, armour and the
//! weapon it was given as the server's orders say, and can shoot at another player. The server's
//! `bot` command and its tests run these.
//!
//! - [`route`]: places, the walking loop, and moving no faster than the server believes.
//! - [`path`]: a recorded path, read from CSV.
//! - [`pilot`]: what the player does, given the time and the server's view (pure).
//! - [`streets`]: a real player's streets written down, and played back as the bot's own.
//! - `body`: its health, armour, weapon and rounds, as a game would report them.
//! - [`trigger`]: its shots at another player.
//! - [`bot`]: the pilot on a connection, stepped with the time passed in.

mod body;
pub mod bot;
pub mod path;
pub mod pilot;
pub mod route;
pub mod streets;
pub mod trigger;

pub use body::{FALLS, FIRST_LOAD, FULL_HEALTH, LOAD_WAIT};
pub use bot::Bot;
pub use path::{Path, PathError};
pub use pilot::{Pilot, Plan};
pub use route::{Circle, Place, TICK};
pub use streets::{Recording, Streets};
pub use trigger::Fire;

#[cfg(test)]
mod fight_tests;
#[cfg(test)]
mod tests;

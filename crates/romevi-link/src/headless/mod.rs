// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game without the game: a headless player that takes a seat over the real protocol and
//! moves as a plan says (stands, walks a loop, replays a recorded path, or sits in a shared
//! vehicle), answering the server's spawns and seats as a game does. The server's `bot` command
//! and its tests run these.
//!
//! - [`route`]: places, the walking loop, and moving no faster than the server believes.
//! - [`path`]: a recorded path, read from CSV.
//! - [`pilot`]: what the player does, given the time and the server's view (pure).
//! - [`streets`]: a real player's streets written down, and played back as the bot's own.
//! - [`bot`]: the pilot on a connection, stepped with the time passed in.

pub mod bot;
pub mod path;
pub mod pilot;
pub mod route;
pub mod streets;

pub use bot::Bot;
pub use path::{Path, PathError};
pub use pilot::{Pilot, Plan};
pub use route::{Circle, Place, TICK};
pub use streets::{Recording, Streets};

#[cfg(test)]
mod tests;

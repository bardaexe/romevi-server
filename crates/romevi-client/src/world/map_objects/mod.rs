// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's broken and looted objects in this game (protocol 32): the game's own objects of
//! the map (a display case, a till) near the player are watched from the object pool
//! (`romevi_game::map_objects`). One that turns broken or looted here is reported
//! (`map.object`), named by its model and the place it was first seen at; one the server holds
//! (the order `mapObjects`) is given that state here, by the game's own natives, and state 0
//! puts it back. Its look runs at the end of the objects' frame step.
//!
//! - [`watch`]: what is seen, wanted and reported, pure over a scene a test fakes.
//! - [`game`]: the scene in the game, and the frame's look.
//! - [`orders`]: the session thread's share.

mod game;
mod orders;
mod watch;

#[cfg(test)]
mod watch_tests;

pub(crate) use game::{leave, tick};
pub(crate) use orders::{clear, holds, moved, orders, requests};

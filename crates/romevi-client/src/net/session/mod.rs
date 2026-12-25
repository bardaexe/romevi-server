// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Being online: the launcher link and the server connection, on their own threads.
//!
//! The game's frame tick never waits on the network. It publishes the local player's state here
//! and reads the other players back, interpolated ([`romevi_session::remote`]); the session
//! thread does the talking (one QUIC connection: requests on a stream, the players' state as
//! datagrams, binary views back the same way). Between two
//! synchronisations it waits on the server's push stream, so what the server sends this player
//! (events, packets) is handled the moment it arrives. Playing needs the
//! launcher: it signs the player in to the server and holds the server's lease, and the game
//! leaves the server as soon as the launcher stops answering.
//!
//! What the frame and the session thread share is `crate::platform::session` (the [`Session`]
//! and its [`Status`]); this module is the thread.

mod inbox;
mod other_runtime;
mod play;
mod portal;
mod seat;
mod thread;

#[cfg(all(test, windows))]
mod live_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod told_again_tests;

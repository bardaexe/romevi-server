// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A bench for how another player moves on this screen, without the game: a made-up (or
//! recorded) player moves, their game samples and sends it with the session's own lane, a
//! connection delays, loses and reorders it, a server stamps it, this game's lane and playback
//! take it in, and a stand-in that walks as the game's peds were recorded to walk is moved
//! after it, frame by frame ([`run`]). [`measure`] says how far behind, how far off, how jumpy
//! and how restless the stand-in was.
//!
//! Every run is the same each time: the clock and the chance are the bench's own.
//! `cargo test -p romevi-client bench_report -- --ignored --nocapture` prints the whole table;
//! with `MOVEMENT_REPLAY=<flight recorder file>;<player id>` it replays what that file has too.

mod measure;
mod network;
mod path;
mod run;
mod tests;
mod walker;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Packets: what the server and a player's game tell each other beyond events.
//!
//! A packet is one JSON document of up to [`MAX_PACKET`] bytes on one line, sent as raw bytes
//! after its frame: the server pushes its own on the player's push stream (`DATA`, see
//! [`crate::push`]) and the game sends its own with `PUSH`. One `DATA` or `PUSH` carries
//! several, a line each, up to [`MAX_PACKET`] bytes. They carry
//! what a page (NUI) is told and what it calls back with, the natives the server runs in a
//! player's game with their results, and in-game functions: their definitions, the runs the
//! server starts, and what the runs give back.

mod codec;
mod page;
#[cfg(test)]
mod tests;
mod to_client;
mod to_server;

pub use codec::{kind, lines, surely_within};
pub use page::{Function, Keys, ModelScreen, ModelScreens, Page};
pub use to_client::ToClient;
pub use to_server::{
    Ambient, Appearance, EventReport, Hit, MAX_APPEARANCES, MAX_CHECK_FINDINGS, MAX_CHECK_TEXT,
    MAX_DIRT, MAX_EVENT_PROPOSALS, MAX_STREET_PROPOSALS, ToServer,
};

/// The largest packet, encoded.
pub const MAX_PACKET: usize = 256 * 1024;
/// The most packets kept for a player who has not taken them yet.
pub const MAX_PENDING: usize = 1024;
/// The most bytes kept for a player who has not taken them yet.
pub const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;
/// The most callbacks a game may send in a second. (A native's result is not counted: the
/// server only takes the ones it asked for.)
pub const MAX_PER_SECOND: usize = 60;
/// The most reports (`Report(data)` in an in-game function) a game sends in a second, all
/// runs together; the server drops the rest.
pub const MAX_REPORTS_PER_SECOND: usize = 30;
/// The largest report's data, as JSON.
pub const MAX_REPORT: usize = 16 * 1024;
/// The longest in-game function, as source text.
pub const MAX_FUNCTION: usize = 64 * 1024;

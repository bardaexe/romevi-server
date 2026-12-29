// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's dedicated multiplayer server: one free-roam world, its seats
//! and every rule the players' games follow.
//!
//! The protocol crate (`romevi-session`) only knows how things travel on the
//! wire, and a game only reports what it observes; the decisions are made here:
//! who may take a seat, which motion is accepted, who sees whom. The server speaks
//! exactly one protocol version (`romevi_session::VERSION`) and refuses any other.
//! It keeps every player's health (`world::fights`), sends each player the others
//! near them as binary deltas (`world::views`), and pushes what it sends a player
//! on its own (typed orders and other packets) over that player's push stream
//! (`LISTEN`, `net::push`).
//! The dependency only goes one way: nothing in the client may depend on this crate.
//!
//! It listens on one UDP port: every game, launcher and look at the server is a QUIC connection
//! (`romevi_quic`), each of its conversations a stream whose first line says what it is
//! ([`Hub::serve_stream`]), and players' state comes as datagrams (`net::datagrams`).
//!
//! [`Hub::serve_stream`]: crate::app::Hub::serve_stream
#[macro_use]
pub mod log;
mod app;
pub mod console;
pub mod guard;
#[cfg(test)]
mod heard;
pub mod mods;
mod net;
pub mod panel;
mod resources;
pub use resources::{Assets, asset_tools};
pub mod config;
pub mod identity;
pub mod portal;
pub mod rcon;
#[doc(hidden)]
pub mod reference;
pub mod store;
pub mod update;
mod world;
pub use app::mods::NewerMods;
pub use app::panel::{After, Close, PanelOptions};
pub use app::reach::{RouterPort, forward_port};
pub use app::server::{Closer, Server, ServerOptions};
pub use net::owner_relay::RelaySettings;
pub use net::reach::ReachSettings;
pub use net::server_list::{Reports, ServerList};
pub use rcon::RconSettings;

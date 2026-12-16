// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's dedicated multiplayer server: one free-roam world, its seats
//! and every rule the players' games follow.
//!
//! The client crate (`romevi-session`) only knows how things travel on the
//! wire and reports what its game observes; the decisions are made here: who
//! may take a seat, which motion is accepted, who sees whom. The server speaks
//! exactly one protocol version (`romevi_session::VERSION`) and refuses any other.
//! It keeps every player's health (`fights`), sends each player the others
//! near them as binary deltas (`views`), and pushes what it sends a player on
//! its own (events, packets) over that player's push stream (`LISTEN`, `push`).
//! The dependency only goes one way: nothing in the client may depend on this crate.
//!
//! It listens on one UDP port: every game, launcher and look at the server is a QUIC connection
//! (`romevi_quic`), each of its conversations a stream whose first line says what it is
//! ([`Hub::serve_stream`]), and players' state comes as datagrams (`datagrams`).
#[macro_use]
pub mod log;
mod app;
pub mod console;
mod net;
mod resources;
pub use resources::Assets;
pub mod accounts;
pub mod auth;
mod blasts;
mod buckets;
pub mod config;
mod datagrams;
pub mod discovery;
mod driving;
mod entities;
mod features;
mod fights;
mod launcher;
mod moderation;
mod money;
pub mod names;
mod npcs;
pub mod portal;
mod profiles;
mod props;
mod referee;
mod streets;
#[doc(hidden)]
pub mod surface;
pub mod ticket;
mod token;
mod ui;
mod validate;
mod views;
mod voice;
mod world;
pub use app::server::{Closer, Server, ServerOptions};

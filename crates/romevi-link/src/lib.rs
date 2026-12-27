// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's link to one server: the QUIC connection ([`Connection`]), its control, push and
//! files streams, the datagram lane, the in-memory pipe the tests use in place of a stream, and
//! a headless player that uses all of it ([`headless`]).
//!
//! What travels on the link (frames, packets, deltas, and what each means) is
//! `romevi-session`'s; this crate only carries it. A page host reads pages through the session
//! crate alone and never opens a socket.

/// The transport: QUIC connections, streams and datagrams, the server's key and how a game
/// trusts it.
pub use romevi_quic as quic;

pub mod asset_cache;
pub mod asset_fetch;
mod capture;
mod connect;
mod connection;
pub mod discovery;
pub mod error;
mod files;
mod goodbye;
pub mod headless;
mod inspect;
pub mod memory;
pub mod nui_cache;
pub mod punch;
mod push;
mod stream;
mod tries;

pub use capture::CaptureLink;
pub use connect::connect;
pub use connection::{Connection, Joining, VoiceLane};
pub use files::FilesLink;
pub use goodbye::Goodbye;
pub use inspect::inspect;
pub use punch::{Introducer, Punch};
pub use push::Listener;
pub use stream::Stream;

#[cfg(test)]
mod asset_tests;
#[cfg(test)]
mod datagram_tests;
#[cfg(test)]
mod wire_tests;

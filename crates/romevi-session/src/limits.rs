// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The protocol's limits, timeouts and fixed words.

use crate::{nui, packet};
use std::time::Duration;

/// Where a server listens when its owner sets no address.
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:46060";

/// The longest text frame, in bytes, its newline not counted.
pub const FRAME_LIMIT: usize = 8192;
/// The most players a server holds unless its owner raises it (`set max_players`, phase 5).
pub const MAX_PLAYERS: usize = 8;
/// The most players the protocol carries: what a server's owner may raise `max_players` to,
/// and the most slots a game accepts in a roster or a server's listing.
pub const PLAYER_CEILING: usize = 128;
/// How long a player may take, after joining, to report free roam (`LOADED ... free-roam`).
pub const FREE_ROAM_WITHIN: Duration = Duration::from_secs(300);
/// The word `LOADED` carries: the client ended the game's story.
pub const FREE_ROAM: &str = "free-roam";
/// How long a game that lost its connection keeps trying to get back on the server before it
/// gives up and closes. The server keeps the dropped seat as long (its grace time), so a game
/// that comes back within it takes the same seat back (`romevi_link::Connection::resume`).
pub const RECONNECT_WINDOW: Duration = Duration::from_secs(60);
/// How long opening a stream on a connection may take (control, files, push, voice, inspect).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How long one whole frame may take to arrive, and how long a write on a [`Wire`](crate::Wire) may wait.
pub const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
/// The only game mode: the word `STATE`, the server list and the portal use.
pub const MODE: &str = "free-roam";
/// The role word every player carries in `JOIN` and `STATE`. Protocol 10
/// keeps the field; there is no other role.
pub const PLAYER_ROLE: &str = "guest";

/// The most pieces of one look ([`crate::look::Look`]): a whole person (head, eyes, teeth, body
/// skin, hair, clothes, make-up) is well under it, and 128 players' looks at this size still
/// fit one packet many times over.
pub const MAX_LOOK_PIECES: usize = 64;

/// The most raw bytes one frame may be followed by: a blob chunk or a packet.
pub const MAX_DATA: usize = if nui::BLOB_CHUNK > packet::MAX_PACKET {
    nui::BLOB_CHUNK
} else {
    packet::MAX_PACKET
};

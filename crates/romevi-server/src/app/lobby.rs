// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The world as the server holds it ([`Lobby`]): each seat with the server's side of it
//! ([`SeatLink`]), which the world's rules do not look into but through
//! [`crate::world::roster::Sight`].
use crate::world::sight::{Reason, Subject};
use crate::{
    net::datagrams,
    world::{self, roster::Sight, views},
};
use romevi_session::{PlayerId, entity::EntityId};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The world, each seat with its [`SeatLink`]: what the hub keeps under its one lock.
pub(crate) type Lobby = world::World<SeatLink>;

/// One seat, with its [`SeatLink`].
pub(crate) type Seat = world::roster::Seat<SeatLink>;

/// The server's side of a seat: the connection's own state, which the world's rules do not need.
pub(crate) struct SeatLink {
    /// The sequence and spacing of this seat's syncs (datagrams).
    pub(crate) datagram: datagrams::Peer,
    /// What this player is sent of the others: its own lock, so views are made side by side.
    pub(crate) viewer: Arc<Mutex<views::Viewer>>,
    /// The launcher lease the game joined with.
    pub(crate) launcher: Option<String>,
    /// The token that takes the seat back (`RESUME`). Compared in constant time, never logged.
    pub(crate) token: String,
    /// The place types and game systems resources set for this player alone: laid over the
    /// owner's switches in what their game is sent. Kept when the seat is taken back on another
    /// connection, gone with the seat.
    pub(crate) game_systems: world::features::Overrides,
}

impl SeatLink {
    /// The server's side of a seat taken with `token` and launcher lease `launcher`.
    pub(crate) fn new(token: String, launcher: Option<String>) -> Self {
        Self {
            datagram: Default::default(),
            viewer: Arc::default(),
            launcher,
            token,
            game_systems: Default::default(),
        }
    }
}

impl Sight for SeatLink {
    fn shows(&self, id: PlayerId) -> bool {
        self.viewer
            .lock()
            .is_ok_and(|viewer| viewer.shown().contains(&id))
    }

    fn in_range(&self, id: EntityId) -> bool {
        self.viewer
            .lock()
            .is_ok_and(|viewer| viewer.entities_in_range().contains(&id))
    }

    fn saw(&self, subject: Subject, now: Instant, within: Duration) -> bool {
        self.viewer
            .lock()
            .is_ok_and(|viewer| viewer.saw(subject, now, within))
    }

    fn reason(&self, subject: Subject) -> Option<Reason> {
        self.viewer.lock().ok()?.reason(subject)
    }
}

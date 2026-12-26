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
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, AtomicUsize},
};
use std::time::{Duration, Instant};

/// The world, each seat with its [`SeatLink`]: what the hub keeps under its one lock.
pub(crate) type Lobby = world::World<SeatLink>;

/// What the world counts of itself (`crate::world::rules::counts`), read without its lock.
pub(crate) struct Counts {
    /// `World::changes`: whether the players and seats the script host read may have changed
    /// since.
    pub(crate) changes: Arc<AtomicU64>,
    /// `World::playing`: how many players are connected.
    pub(crate) playing: Arc<AtomicUsize>,
}

impl Counts {
    pub(crate) fn of(lobby: &Lobby) -> Self {
        Self {
            changes: Arc::clone(&lobby.changes),
            playing: Arc::clone(&lobby.playing),
        }
    }
}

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
}

impl SeatLink {
    /// The server's side of a seat taken with `token` and launcher lease `launcher`.
    pub(crate) fn new(token: String, launcher: Option<String>) -> Self {
        Self {
            datagram: Default::default(),
            viewer: Arc::default(),
            launcher,
            token,
        }
    }
}

impl SeatLink {
    /// The same seat's link on a new connection, taken back with `token`.
    pub(crate) fn again(&mut self, token: String) -> Self {
        let viewer = {
            let old = self.viewer.lock().unwrap_or_else(|e| e.into_inner());
            views::Viewer::after(&old)
        };
        Self {
            viewer: Arc::new(Mutex::new(viewer)),
            ..Self::new(token, self.launcher.take())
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

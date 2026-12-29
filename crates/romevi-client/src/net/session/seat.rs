// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The seat on the server: what the game joined with, and how it joins again when the seat is gone.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use romevi_link::{Connection, Introducer, Joining, Punch};
use romevi_session::{Held, PLAYER_ROLE};

use crate::net::reconnect::{self, Unreachable, Window};
use crate::platform::launcher::{self, Joined, Link, Request};

use super::thread::trust;

/// Why joining failed: a reason trying again would not change, or the server's answer.
pub(super) enum Entry {
    /// The words for the player: no key to trust the server by.
    Final(String),
    /// Not tried: the portal cannot be reached now, so nobody comes on a server.
    Kept(Unreachable),
    Session(romevi_session::Error),
}

/// What the game joined the server with, and how it joins again when its seat is gone.
pub(super) struct Seat {
    pub(super) link: Link,
    /// Requests to the launcher are numbered, and the numbers only go up.
    pub(super) counter: Arc<std::sync::atomic::AtomicU64>,
    pub(super) server: String,
    pub(super) address: SocketAddr,
    /// The launcher's lease the game is on the server with, given back when it leaves.
    pub(super) lease: Option<String>,
}

impl Seat {
    fn next(&self) -> u64 {
        self.counter.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Ask the launcher to sign in to the server and open its lease.
    pub(super) fn ask(&self) -> Result<Joined, launcher::Error> {
        let reply = self.link.request(
            self.next(),
            &Request::Join {
                address: self.server.clone(),
                role: PLAYER_ROLE.into(),
                protocol: romevi_session::VERSION.into(),
            },
        )?;
        serde_json::from_value(reply).map_err(|_| launcher::Error::Protocol)
    }

    /// Join with what the launcher gave, trusting the server by the key it gave; the lease is
    /// kept while on the server, and given back when the join fails. While a resource of the
    /// server holds the join, `on_held` hears what it shows.
    pub(super) fn enter(
        &mut self,
        joined: Joined,
        on_held: &mut dyn FnMut(&Held),
    ) -> Result<Connection, Entry> {
        // The launcher named this server's mods anew for this join.
        if let Err(message) = crate::mods::check_join(&self.link, &self.counter) {
            self.give_back(joined.lease);
            return Err(Entry::Final(message));
        }
        let trust = match trust(self.address, joined.key.as_deref()) {
            Ok(trust) => trust,
            Err(message) => {
                self.give_back(joined.lease);
                return Err(Entry::Final(message));
            }
        };
        let punch = joined.punch.map(|with| {
            Arc::new(Punch::new(
                with.stun,
                Box::new(ThroughLauncher {
                    link: self.link.clone(),
                    counter: self.counter.clone(),
                }),
            ))
        });
        let joining = Joining {
            address: self.address,
            trust,
            name: &joined.name,
            key: "",
        };
        match Connection::join_through(
            joining,
            joined.ticket.as_deref(),
            joined.lease.as_deref(),
            punch,
            on_held,
        ) {
            Ok(connection) => {
                crate::platform::target::joined(self.address, joined.key.as_deref());
                let before = std::mem::replace(&mut self.lease, joined.lease);
                self.give_back(before);
                Ok(connection)
            }
            Err(error) => {
                self.give_back(joined.lease);
                Err(Entry::Session(error))
            }
        }
    }

    /// The seat is gone: join again as a new player, with a new sign-in and lease (and the
    /// server's key as the portal lists it now).
    pub(super) fn join_again(
        &mut self,
        on_held: &mut dyn FnMut(&Held),
    ) -> Result<Connection, Entry> {
        let joined = self.ask().map_err(not_joined_again)?;
        self.enter(joined, on_held)
    }

    /// Give a lease back to the launcher.
    pub(super) fn give_back(&self, lease: Option<String>) {
        if let Some(lease) = lease {
            let _ = self.link.request(self.next(), &Request::Leave { lease });
        }
    }
}

/// The first join's words from the launcher: `ask` again while the server is only silent (its disk
/// or the network stands still for a moment), as long as `window` lasts and `wait` (told how
/// long) says to go on. Otherwise why there are none, for the player.
pub(super) fn first_answer(
    window: Window,
    mut ask: impl FnMut() -> Result<Joined, launcher::Error>,
    mut wait: impl FnMut(Duration) -> bool,
) -> Result<Joined, String> {
    loop {
        let words = match ask() {
            Ok(joined) => return Ok(joined),
            Err(launcher::Error::Silent(words)) => words,
            Err(launcher::Error::Refused(words) | launcher::Error::Portal { words, .. })
                if !words.is_empty() =>
            {
                return Err(words);
            }
            Err(_) => return Err(launcher::REQUIRED.to_owned()),
        };
        let Some(left) = window.left(Instant::now()) else {
            return Err(words);
        };
        tracing::warn!("the launcher heard nothing of the server ({words}); asking again");
        if !wait(reconnect::RETRY_EVERY.min(left)) {
            return Err(words);
        }
    }
}

/// The launcher could not join again: the portal cannot be reached, or anything else. Both are
/// tried again.
pub(super) fn not_joined_again(error: launcher::Error) -> Entry {
    tracing::warn!("the launcher could not join again: {error}");
    match error {
        launcher::Error::Portal { offline: true, .. } => Entry::Kept(Unreachable::Offline),
        launcher::Error::Portal { .. } => Entry::Kept(Unreachable::Portal),
        _ => Entry::Session(romevi_session::Error::Io(std::io::Error::other(
            "the launcher could not join",
        ))),
    }
}

/// The portal as a punch's introducer, reached through the launcher: it gives the portal the
/// game's address outside, and the portal has the server knock on it.
struct ThroughLauncher {
    link: Link,
    counter: Arc<std::sync::atomic::AtomicU64>,
}

impl Introducer for ThroughLauncher {
    fn introduce(&self, outside: SocketAddr) -> Result<(), romevi_session::Error> {
        let number = self.counter.fetch_add(1, Ordering::AcqRel) + 1;
        self.link
            .request(
                number,
                &Request::Punch {
                    outside: outside.to_string(),
                },
            )
            .map(|_| ())
            .map_err(|error| {
                tracing::warn!("the launcher could not ask the server to let the game in: {error}");
                romevi_session::Error::Io(std::io::Error::other(
                    "the launcher could not ask the server to let the game in",
                ))
            })
    }
}

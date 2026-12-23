// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relays the owner hosts (`sv_relay`): what the hub keeps of each, and the link each one's
//! thread keeps ([`link`]).
//!
//! Each relay's thread dials the relay's link port from the game socket, opens its tunnel,
//! measures the path, reads the relay's counts and redials when the link is lost. The relay the
//! portal lists ([`Relays::primary`]) is the first linked one in server.toml's order whose pings
//! are answered; a change wakes the lease's worker, so the list follows within a heartbeat.
mod link;

use crate::{Server, net::owner_relay::RelaySettings};
use romevi_relay::link::Stats;
use std::{
    net::SocketAddr,
    sync::{
        Arc, PoisonError, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// Where one relay's link is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Dialling, or waiting to dial again.
    Dialling,
    /// Linked: players come in through it.
    Linked,
    /// Not linked, and why (said once in the log).
    Down(String),
}

/// What the hub knows of one relay.
#[derive(Clone, Debug)]
pub(crate) struct Relay {
    /// As server.toml names it (`host:port` of its link port).
    pub(crate) named: String,
    /// Its link address, once resolved.
    pub(crate) link: Option<SocketAddr>,
    pub(crate) state: State,
    /// Where players connect to it.
    pub(crate) players: Option<SocketAddr>,
    /// The last round trip through its tunnel.
    pub(crate) round_trip: Option<Duration>,
    /// Its pings are answered (three missed in a row take the link down).
    pub(crate) answering: bool,
    /// The relay's counts from its last `STATS`.
    pub(crate) stats: Stats,
}

impl Relay {
    fn new(named: &str) -> Self {
        Self {
            named: named.to_owned(),
            link: None,
            state: State::Dialling,
            players: None,
            round_trip: None,
            answering: false,
            stats: Stats::default(),
        }
    }
}

/// The relays, in server.toml's order.
#[derive(Default)]
pub(crate) struct Relays {
    relays: RwLock<Vec<Relay>>,
    /// Players from the internet may also connect directly (`sv_relay_direct on`).
    direct: std::sync::atomic::AtomicBool,
    /// Counts each change of [`Relays::primary`].
    changes: AtomicU64,
}

impl Relays {
    /// Every relay as it is now.
    pub(crate) fn all(&self) -> Vec<Relay> {
        self.relays
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether the server is behind relays.
    pub(crate) fn on(&self) -> bool {
        !self
            .relays
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
    }

    /// Whether players from the internet also connect directly.
    pub(crate) fn direct(&self) -> bool {
        self.direct.load(Ordering::Acquire)
    }

    /// Where players are sent: the players' address of the first linked relay, in server.toml's
    /// order, whose pings are answered.
    pub(crate) fn primary(&self) -> Option<SocketAddr> {
        let relays = self.relays.read().unwrap_or_else(PoisonError::into_inner);
        relays
            .iter()
            .find(|relay| relay.state == State::Linked && relay.answering)
            .and_then(|relay| relay.players)
    }

    /// How many times the primary relay changed: the lease's worker heartbeats early when it
    /// moves.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    /// Changes relay `index` with `change`, counting a change of the primary relay.
    pub(crate) fn update(&self, index: usize, change: impl FnOnce(&mut Relay)) {
        let before = self.primary();
        {
            let mut relays = self.relays.write().unwrap_or_else(PoisonError::into_inner);
            if let Some(relay) = relays.get_mut(index) {
                change(relay);
            }
        }
        if self.primary() != before {
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn set(&self, settings: &RelaySettings) {
        *self.relays.write().unwrap_or_else(PoisonError::into_inner) = settings
            .relays
            .iter()
            .map(|named| Relay::new(named))
            .collect();
        self.direct.store(settings.direct, Ordering::Release);
    }
}

impl Server {
    /// Links to the relays `settings` name, one thread each (`romevi-relay-link`), until the
    /// server is gone. Players whose address is this PC's pass a relay that is on this PC too
    /// (a development server's try-out, the tests).
    pub fn start_relays(&self, settings: &RelaySettings) -> std::io::Result<()> {
        let Some(secret) = settings.secret.clone().filter(|_| settings.on()) else {
            return Ok(());
        };
        let hub = &self.shared;
        hub.owner_relays.set(settings);
        for (index, named) in settings.relays.iter().enumerate() {
            link::start(Arc::downgrade(hub), index, named.clone(), secret.clone())?;
        }
        Ok(())
    }
}

impl crate::app::Hub {
    /// One line about the relays, for `reach`.
    pub(crate) fn relays_line(&self) -> Option<String> {
        let relays = &self.owner_relays;
        if !relays.on() {
            return None;
        }
        let direct = match relays.direct() {
            true => "direct joins from the internet on",
            false => "direct joins from the internet off",
        };
        Some(match relays.primary() {
            Some(players) => format!("behind a relay · players connect to {players} · {direct}"),
            None => format!("behind a relay · none linked · {direct}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relays(names: &[&str]) -> Relays {
        let relays = Relays::default();
        relays.set(&RelaySettings {
            relays: names.iter().map(|name| (*name).to_owned()).collect(),
            secret: None,
            direct: false,
        });
        relays
    }

    fn linked(players: &str) -> impl FnOnce(&mut Relay) {
        let players: SocketAddr = players.parse().unwrap();
        move |relay| {
            relay.state = State::Linked;
            relay.answering = true;
            relay.players = Some(players);
        }
    }

    #[test]
    fn the_primary_is_the_first_linked_relay_that_answers() {
        let relays = relays(&["a:1", "b:1"]);
        assert_eq!(relays.primary(), None);
        relays.update(1, linked("203.0.113.2:46060"));
        assert_eq!(relays.primary(), Some("203.0.113.2:46060".parse().unwrap()));
        relays.update(0, linked("203.0.113.1:46060"));
        assert_eq!(relays.primary(), Some("203.0.113.1:46060".parse().unwrap()));
        assert_eq!(relays.changes(), 2);
        relays.update(0, |relay| relay.answering = false);
        assert_eq!(relays.primary(), Some("203.0.113.2:46060".parse().unwrap()));
        relays.update(0, |relay| relay.state = State::Down("lost".to_owned()));
        assert_eq!(relays.changes(), 3, "no change, no count");
    }
}

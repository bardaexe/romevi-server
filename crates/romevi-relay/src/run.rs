// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A running relay: its two sockets and its threads.
//!
//! - The players' thread (`romevi-relay-players`) reads players' datagrams, lets the flow table
//!   admit them and seals them to the linked server; it also ends idle flows every
//!   [`SWEEP_EVERY`].
//! - The link thread (`romevi-relay-accept`) takes link connections; each gets a thread
//!   (`romevi-relay-link`) that runs the handshake and then sends `STATS` until the link ends. A
//!   new link that proved the secret replaces the one before (a restarted server links at once).
//! - The link endpoint's own I/O thread opens the server's frames and sends their packets on to
//!   players ([`Forward::to_player`]).

use crate::{
    config::RelaySettings,
    forward::Forward,
    link::{self, Line, STATS_EVERY, Stats, close},
    log,
    secret::Secret,
};
use romevi_quic::{Connection, Endpoint, tunnel::Keys};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// How often the blocking threads look whether the relay is stopping.
const POLL: Duration = Duration::from_millis(250);
/// How often idle flows are ended.
pub const SWEEP_EVERY: Duration = Duration::from_secs(1);
/// Room for any datagram (larger than the largest UDP payload either side sends).
const DATAGRAM_ROOM: usize = 2048;
/// How long a stopping relay waits for its close to go out.
const CLOSE_TIME: Duration = Duration::from_secs(1);

/// The link in use.
struct Current {
    generation: u64,
    connection: Connection,
}

struct Shared {
    endpoint: Endpoint,
    forward: Arc<Forward>,
    secret: Secret,
    public: Option<String>,
    players_port: u16,
    current: Mutex<Option<Current>>,
    changed: Condvar,
    generation: AtomicU64,
    stopping: AtomicBool,
    unlinked: AtomicU64,
}

/// A running relay. Dropping it stops it.
pub struct Relay {
    shared: Arc<Shared>,
    players: SocketAddr,
    threads: Vec<JoinHandle<()>>,
}

impl Relay {
    /// Binds the players' and the link ports and starts serving.
    pub fn start(settings: &RelaySettings) -> io::Result<Self> {
        let players = UdpSocket::bind(settings.players)?;
        players.set_read_timeout(Some(POLL))?;
        let players_address = players.local_addr()?;
        let endpoint = Endpoint::server(
            settings.link,
            &settings.secret.identity(),
            link::relay_config(),
        )?;
        let forward = Arc::new(Forward::new(
            Instant::now(),
            settings.limits,
            players.try_clone()?,
        ));
        let shared = Arc::new(Shared {
            endpoint,
            forward,
            secret: settings.secret.clone(),
            public: settings.public.clone(),
            players_port: players_address.port(),
            current: Mutex::new(None),
            changed: Condvar::new(),
            generation: AtomicU64::new(0),
            stopping: AtomicBool::new(false),
            unlinked: AtomicU64::new(0),
        });
        let threads = vec![
            spawn("romevi-relay-players", &shared, move |shared| {
                read_players(&shared, &players)
            })?,
            spawn("romevi-relay-accept", &shared, |shared| {
                accept_links(&shared)
            })?,
        ];
        Ok(Self {
            shared,
            players: players_address,
            threads,
        })
    }

    /// Where players connect.
    pub fn players_address(&self) -> SocketAddr {
        self.players
    }

    /// Where the game server connects.
    pub fn link_address(&self) -> io::Result<SocketAddr> {
        self.shared.endpoint.local_addr()
    }

    /// The linked server's address as the relay sees it now.
    pub fn server(&self) -> Option<SocketAddr> {
        current(&self.shared).as_ref()?;
        self.shared.endpoint.tunnel_server()
    }

    /// Waits until a server is linked, or `deadline` passes; its address.
    pub fn wait_linked(&self, deadline: Instant) -> Option<SocketAddr> {
        let mut guard = current(&self.shared);
        while guard.is_none() {
            let left = deadline.checked_duration_since(Instant::now())?;
            guard = self
                .shared
                .changed
                .wait_timeout(guard, left)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        drop(guard);
        self.shared.endpoint.tunnel_server()
    }

    /// How many links proved the secret since the start.
    pub fn links(&self) -> u64 {
        self.shared.generation.load(Ordering::Acquire)
    }

    /// What the relay counted.
    pub fn stats(&self) -> Stats {
        self.shared.forward.stats()
    }

    /// Players' datagrams dropped because no server was linked.
    pub fn unlinked_drops(&self) -> u64 {
        self.shared.unlinked.load(Ordering::Relaxed)
    }

    /// Closes the link (the server is told the relay stopped) and stops serving; dropping the
    /// relay frees both ports.
    pub fn stop(&mut self) {
        if self.shared.stopping.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(link) = current(&self.shared).take() {
            link.connection.close(close::STOPPING, "the relay stopped");
        }
        self.shared.endpoint.tunnel_stop();
        self.shared
            .endpoint
            .close(close::STOPPING, "the relay stopped");
        self.shared
            .endpoint
            .wait_idle(Some(Instant::now() + CLOSE_TIME));
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.stop();
    }
}

fn current(shared: &Shared) -> MutexGuard<'_, Option<Current>> {
    shared
        .current
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn spawn(
    name: &str,
    shared: &Arc<Shared>,
    body: impl FnOnce(Arc<Shared>) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    let shared = Arc::clone(shared);
    thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || body(shared))
}

/// The players' thread: admit, seal, send; sweep now and then.
fn read_players(shared: &Shared, players: &UdpSocket) {
    let mut buffer = [0u8; DATAGRAM_ROOM];
    let mut swept = Instant::now();
    while !shared.stopping.load(Ordering::Acquire) {
        // A timeout, or (on Windows) an earlier send's port-unreachable report: read on.
        if let Ok((read, from)) = players.recv_from(&mut buffer) {
            let packet = &buffer[..read];
            if shared.forward.from_player(Instant::now(), from, packet)
                && shared.endpoint.tunnel_send(from, packet).is_err()
            {
                shared.unlinked.fetch_add(1, Ordering::Relaxed);
            }
        }
        let now = Instant::now();
        if now.duration_since(swept) >= SWEEP_EVERY {
            shared.forward.sweep(now);
            swept = now;
        }
    }
}

/// The link thread: each new link connection gets a thread of its own.
fn accept_links(shared: &Arc<Shared>) {
    while !shared.stopping.load(Ordering::Acquire) {
        match shared.endpoint.accept(Some(Instant::now() + POLL)) {
            Ok(connection) => {
                let served = spawn("romevi-relay-link", shared, move |shared| {
                    serve_link(&shared, connection)
                });
                if let Err(error) = served {
                    log::warn(&format!("a link could not be served: {error}"));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
}

/// One link: the handshake, then `STATS` until it ends.
fn serve_link(shared: &Arc<Shared>, connection: Connection) {
    let from = connection.remote_address();
    let accepted = match link::accept(
        &connection,
        &shared.secret,
        shared.players_port,
        shared.public.as_deref(),
    ) {
        Ok(Ok(accepted)) => accepted,
        Ok(Err(why)) => {
            log::warn(&format!(
                "a server at {} was refused: {}",
                shown(from),
                refusal_text(why)
            ));
            connection.close(close::REFUSED, "link refused");
            return;
        }
        Err(error) => {
            log::write(
                log::Level::Debug,
                &format!("a link from {} broke off: {error}", shown(from)),
            );
            connection.close(close::REFUSED, "link refused");
            return;
        }
    };
    let generation = install(shared, &connection, accepted.server, accepted.keys);
    log::info(&format!(
        "server {} linked · players connect to port {}",
        accepted.server, shared.players_port
    ));
    loop {
        let next = Instant::now() + STATS_EVERY;
        if connection.wait_closed(Some(next)).is_some() {
            break;
        }
        let stats = Line::Stats(shared.forward.stats());
        if accepted.lines.send(&stats, Some(next)).is_err() {
            break;
        }
    }
    uninstall(shared, generation);
}

/// Makes `connection` the link in use, closing the one before.
fn install(shared: &Arc<Shared>, connection: &Connection, server: SocketAddr, keys: Keys) -> u64 {
    let generation = shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
    let mut guard = current(shared);
    if let Some(old) = guard.take() {
        old.connection
            .close(close::REPLACED, "a newer link took this one's place");
    }
    let forward = Arc::clone(&shared.forward);
    shared
        .endpoint
        .tunnel_serve(server, keys, move |delivered| {
            forward.to_player(Instant::now(), &delivered);
        });
    *guard = Some(Current {
        generation,
        connection: connection.clone(),
    });
    shared.changed.notify_all();
    generation
}

/// The link of `generation` ended: if it is still the one in use, the tunnel stops.
fn uninstall(shared: &Shared, generation: u64) {
    let mut guard = current(shared);
    if guard.as_ref().map(|link| link.generation) != Some(generation) {
        return;
    }
    *guard = None;
    shared.endpoint.tunnel_stop();
    shared.changed.notify_all();
    if !shared.stopping.load(Ordering::Acquire) {
        log::info("the server's link ended; waiting for it to link again");
    }
}

fn shown(address: Option<SocketAddr>) -> String {
    address.map_or_else(
        || "an unknown address".to_owned(),
        |address| address.to_string(),
    )
}

fn refusal_text(why: link::Refusal) -> &'static str {
    match why {
        link::Refusal::Secret => "its proof did not match relay_secret",
        link::Refusal::Version => "it speaks another link version",
    }
}

#[cfg(test)]
mod tests;

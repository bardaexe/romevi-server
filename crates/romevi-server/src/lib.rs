// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's dedicated multiplayer server: one free-roam world, its seats
//! and every rule the players' games follow.
//! It keeps every player's health (`fights`), sends each player the others
//! near them as binary deltas (`views`), and pushes what it sends a player on
//! its own (events, packets) over that player's push stream (`LISTEN`, `push`).
//!
//! It listens on one UDP port: every game, launcher and look at the server is a QUIC connection
//! (`romevi_quic`), each of its conversations a stream whose first line says what it is
//! ([`Shared::serve_stream`]), and players' state comes as datagrams (`datagrams`).
use std::{collections::{BTreeMap, HashMap}, io, net::SocketAddr, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering}}, thread, time::{Duration, Instant}}; // B-b stub
use romevi_quic::{Close, Endpoint, Fingerprint, Identity};
use romevi_session::{
    Duplex, Error, FREE_ROAM, FREE_ROAM_WITHIN, MAX_PLAYERS, MODE, Motion, PLAYER_CEILING,
    PLAYER_ROLE, Player, PlayerId, VERSION, Wire, parse_field, push, validate_key, validate_name,
}; // B-b stub
#[macro_use]
pub mod log;
pub mod console;
mod resources; // B-b stub
pub use resources::Assets;
mod blasts;
mod buckets;
pub mod config;
mod datagrams; // B-b stub
pub mod discovery; // B-b stub
mod driving;
mod entities;
mod features;
mod fights;
mod launcher;
mod moderation;
mod money;
mod npcs;
pub mod portal;
mod profiles;
mod props;
mod referee;
mod streets;
#[doc(hidden)]
pub mod surface;
mod ui;
mod views;
mod voice;
mod world;
use fights::Standing;
pub mod accounts; // B-b stub
pub mod auth; // B-b stub
pub mod names; // B-b stub
pub mod ticket; // B-b stub
mod token;
mod validate;
use validate::MotionCheck; // B-b stub
/// Streams served at once (a thread each): a player's control, push and files streams, its voice
/// and its launcher's lease, at the most players the protocol carries, and room for those
/// joining or looking. (Connections are capped by the transport: `romevi_quic::Limits`.)
const MAX_STREAM_WORKERS: usize = 5 * romevi_session::PLAYER_CEILING + 64;
const MIN_REQUEST_GAP: Duration = Duration::from_millis(25); // B-b §1.1 MIN_REQUEST_GAP
/// The largest sync a game sends: a full sample, its header and its reports.
const MAX_SYNC: usize = 64
    + romevi_session::state::MAX_ENTRY
    + romevi_session::state::MAX_REPORTS * romevi_session::state::MAX_REPORT_BYTES;
/// How often a push stream carries the world's clock (`romevi:world`).
const CLOCK_EVERY: Duration = Duration::from_secs(60);
const GRACE: Duration = romevi_session::RECONNECT_WINDOW; // B-b §1.2 GRACE
pub struct ServerOptions { pub listen: SocketAddr, pub capacity: usize, pub key: String } // B-b §1.3 ServerOptions
struct Seat { datagram: datagrams::Peer, spawned: bool, launcher: Option<String>, connection: u64, left: Option<Instant>, loaded: Option<u64>, waiting: Instant, motion: MotionCheck, viewer: Arc<Mutex<views::Viewer>>, standing: Standing, heard: Option<Instant>, profile: Option<u64>, account: Option<String> } // B-b §2.1 Seat
struct Lobby { players: BTreeMap<PlayerId, Player>, seats: BTreeMap<PlayerId, Seat>, world_epoch: u64, entities: entities::Registry } // B-b §2.2 Lobby
pub struct Server { shared: Arc<Shared> } // B-b §2.3 Server
/// The QUIC connection a stream arrived on, and the seat bound to it once `JOIN` or `RESUME`
/// succeeded on its control stream: `LISTEN`, `FILES` and `VOICEJOIN` act for that seat.
pub(crate) struct Link {
    /// None for a test's in-memory streams.
    quic: Option<romevi_quic::Connection>,
    /// The seat's player and its connection number.
    seat: Mutex<Option<(PlayerId, u64)>>,
    /// A control stream was opened on it (one a connection).
    control: AtomicBool,
    /// A files stream is open on it (one at a time).
    files: AtomicBool,
}

impl Link {
    fn new(quic: Option<romevi_quic::Connection>) -> Self {
        Self {
            quic,
            seat: Mutex::new(None),
            control: AtomicBool::new(false),
            files: AtomicBool::new(false),
        }
    }

    fn seat(&self) -> Option<(PlayerId, u64)> {
        *self.seat.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The QUIC connections that hold seats: by the seat's connection number (to close them with a
/// code), and each seat by its connection's id (for its datagrams).
#[derive(Default)]
struct Links {
    by_number: BTreeMap<u64, romevi_quic::Connection>,
    seats: HashMap<u64, (PlayerId, u64)>,
}

struct Shared { public_name: std::sync::RwLock<Option<String>>, portal_id: std::sync::RwLock<Option<String>>, account_only: AtomicBool, world: std::sync::OnceLock<world::Service>, money: std::sync::OnceLock<money::Store>, require_launcher: AtomicBool, launchers: launcher::Registry, removals: moderation::Pending, capacity: AtomicUsize, slot_limit: AtomicUsize, load: Load, key: String, endpoint: Endpoint, server_key: Fingerprint, links: Mutex<Links>, stream_workers: AtomicUsize, lobby: Mutex<Lobby>, accounts: std::sync::OnceLock<auth::Auth>, resources: std::sync::OnceLock<resources::Service>, voice: std::sync::OnceLock<Mutex<voice::Relay>>, permissions: romevi_script::ace::Aces, console: std::sync::RwLock<console::Catalog>, convars: romevi_script::Convars, config_directory: std::sync::OnceLock<std::path::PathBuf>, presence: Mutex<BTreeMap<u64, serde_json::Value>>, profiles: profiles::Broker, blobs: std::sync::RwLock<Arc<BTreeMap<String, Arc<Vec<u8>>>>>, rules: Mutex<fights::Rules>, blasts: Mutex<blasts::Book>, relations: Mutex<npcs::Relations>, street_models: Mutex<BTreeMap<u64, std::collections::BTreeSet<String>>>, streams: Mutex<BTreeMap<PlayerId, (u64, std::sync::mpsc::Sender<resources::Outgoing>)>>, started: Instant, address: SocketAddr } // B-b §2.4 Shared
impl Server { // B-b stub
    pub fn bind(options: ServerOptions) -> io::Result<Self> { todo!("B-b §3.1 bind") }
    pub fn bind_accounts(options: ServerOptions) -> io::Result<Self> { todo!("B-b §3.2 bind_accounts") }
    /// [`Server::bind_accounts`] with the server's own key (kept in `db/profiles.redb`).
    pub fn bind_accounts_as(mut options: ServerOptions, identity: &Identity) -> io::Result<Self> {
        options.key.clear();
        Self::bind_access(options, true, identity)
    } // B-b stub
    fn bind_access(options: ServerOptions, account_only: bool, identity: &Identity) -> io::Result<Self> { todo!("B-b §3.4 bind_access") }

    /// A server (no accounts) on an in-memory link: a test's lossy network.
    #[cfg(test)]
    pub(crate) fn bind_on(options: ServerOptions, link: romevi_quic::MemoryLink) -> Self {
        let identity = fresh_identity().expect("a server key");
        let endpoint =
            Endpoint::server_on(link, &identity, romevi_quic::Config::server()).expect("endpoint");
        Self::on(options, false, endpoint, identity.fingerprint())
    }

    fn on(options: ServerOptions, account_only: bool, endpoint: Endpoint, server_key: Fingerprint) -> Self { todo!("B-b §3.5 on") }
    pub fn set_accounts(&self, accounts: auth::Auth) { todo!("B-b §3.6 set_accounts") }
    pub fn require_launcher(&self) { todo!("B-b §3.7 require_launcher") }
    pub fn set_world(&self, path: &std::path::Path, weather: Option<u32>) -> anyhow::Result<()> { todo!("B-b §3.8 set_world") }
    pub fn local_addr(&self) -> io::Result<SocketAddr> { todo!("B-b §3.9 local_addr") }
    /// The server's key: what the portal lists and games pin.
    pub fn server_key(&self) -> Fingerprint {
        self.shared.server_key
    }
    /// What closes every connection when the server stops ([`Closer::close`]).
    pub fn closer(&self) -> Closer {
        Closer(self.shared.endpoint.clone())
    } // B-b stub
    pub fn run(&self) -> io::Result<()> { todo!("B-b §3.11 run") }

    /// Serve connections on threads of their own (tests).
    #[cfg(test)]
    pub(crate) fn serve_in_background(&self) {
        datagrams::start(&self.shared).expect("the state thread");
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || accept(&shared));
    }
}

/// Closing the server: every connection is closed with [`Close::Stopping`], so the games start
/// reconnecting at once.
pub struct Closer(Endpoint);

impl Closer {
    /// Closes every connection and refuses new ones; waits at most a second for the last
    /// packets to go.
    pub fn close(&self) {
        self.0.close(Close::Stopping.code(), word(Close::Stopping));
        self.0
            .wait_idle(Some(Instant::now() + Duration::from_secs(1)));
    }
}

/// A server dropped (a test's end) closes its connections.
impl Drop for Server {
    fn drop(&mut self) {
        self.shared
            .endpoint
            .close(Close::Stopping.code(), word(Close::Stopping));
    }
}

/// The reason word a close code goes with: the `ERROR` word of the same thing.
fn word(close: Close) -> &'static str {
    match close {
        Close::Left => "left",
        Close::Kicked => "kicked",
        Close::Banned => "banned",
        Close::Story => "story",
        Close::Launcher => "launcher",
        Close::Replaced => "replaced",
        Close::Stopping => "stopping",
        Close::Full => "full",
    }
}

/// A server key of its own, new each time.
fn fresh_identity() -> io::Result<Identity> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|error| io::Error::other(error.to_string()))?;
    Identity::from_seed(&seed).map_err(io::Error::other)
}

fn accept(shared: &Arc<Shared>) -> io::Result<()> { todo!("B-b §4.1 accept") }

/// A connection's files stream, open while this is kept.
struct FilesOpen<'a>(&'a Link);

impl Drop for FilesOpen<'_> {
    fn drop(&mut self) {
        self.0.files.store(false, Ordering::Release);
    }
}

struct Member<'a> { server: &'a Shared, id: PlayerId, connection: u64 } // B-b §2.5 Member
/// What the games' syncs have cost the server since it started: how many, the time spent
/// answering them, the part of it under the world's lock (which one sync at a time holds), and
/// their bytes each way.
#[derive(Default)]
pub(crate) struct Load {
    syncs: AtomicU64,
    nanos: AtomicU64,
    held: AtomicU64,
    received: AtomicU64,
    sent: AtomicU64,
}

impl Load {
    fn count(&self, started: Instant, received: usize, sent: usize) {
        let nanos = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.syncs.fetch_add(1, Ordering::Relaxed);
        self.nanos.fetch_add(nanos, Ordering::Relaxed);
        self.received.fetch_add(received as u64, Ordering::Relaxed);
        self.sent.fetch_add(sent as u64, Ordering::Relaxed);
    }

    /// A sync held the world's lock from `since` until now.
    fn held(&self, since: Instant) {
        let nanos = u64::try_from(since.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.held.fetch_add(nanos, Ordering::Relaxed);
    }

    /// Syncs, nanoseconds answering them, nanoseconds of it under the world's lock, bytes
    /// received, bytes sent.
    pub(crate) fn read(&self) -> [u64; 5] {
        [
            &self.syncs,
            &self.nanos,
            &self.held,
            &self.received,
            &self.sent,
        ]
        .map(|n| n.load(Ordering::Relaxed))
    }
}

struct Requester { id: PlayerId, connection: u64 } // B-b §2.6 Requester
impl Server {
    /// The server's owner (the portal account that holds the license): always an admin. Never
    /// stored: it comes from the license's lease at every start.
    pub fn set_owner(&self, owner: Option<String>) {
        self.shared
            .permissions
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .set_owner(owner);
    }

    /// The ACEs and principals server.cfg set up; the owner stays as it was.
    pub fn set_permissions(&self, mut permissions: romevi_script::ace::Permissions) {
        let mut slot = self
            .shared
            .permissions
            .write()
            .unwrap_or_else(|e| e.into_inner());
        permissions.set_owner(slot.owner().map(str::to_owned));
        *slot = permissions;
    }
}

impl Shared { // B-b stub
    /// The player's principals: `player.<id>` and their identifiers
    /// (`identifier.account:<portal account>`, `identifier.romevi:<profile>`), in the order
    /// `player:GetIdentifiers()` gives them.
    fn principals(&self, id: PlayerId, seat: &Seat) -> Vec<String> {
        let mut list = vec![format!("player.{}", id.get())];
        if let Some(account) = &seat.account {
            list.push(format!("identifier.account:{account}"));
        }
        if let Some(profile) = seat.profile {
            list.push(format!("identifier.romevi:{profile}"));
        }
        list
    }

    /// The player is in `group.admin`: the server's owner, or made a member of it.
    fn is_admin(&self, id: PlayerId, seat: &Seat) -> bool {
        self.permissions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .member(&self.principals(id, seat), romevi_script::ace::ADMINS)
    }
    /// A script's `GetPlayerProfile` call for `player`: their portal account, and whether their
    /// launcher shows prompts, go with it to the portal (profiles.rs).
    fn profile_call(&self, player: u64, id: u64, fields: Vec<String>) {
        let (account, lease) = self
            .lobby
            .lock()
            .ok()
            .and_then(|lobby| {
                let seat = lobby.seats.get(&PlayerId::new(player))?;
                Some((seat.account.clone(), seat.launcher.clone()))
            })
            .unwrap_or_default();
        let prompt = lease.is_some_and(|token| self.launchers.prompts(&token));
        self.profiles.ask(profiles::Call {
            player,
            id,
            fields,
            account,
            prompt,
        });
    }

    /// The portal accounts of the players connected now, each once.
    fn playing_accounts(&self) -> Vec<String> {
        let Ok(lobby) = self.lobby.lock() else {
            return Vec::new();
        };
        let accounts: std::collections::BTreeSet<String> = lobby
            .seats
            .values()
            .filter(|seat| seat.left.is_none() && seat.connection != 0)
            .filter_map(|seat| seat.account.clone())
            .collect();
        accounts.into_iter().collect()
    }
    fn requires_spawn(&self) -> bool { todo!("B-b §5.7 requires_spawn") }
    fn expire_lobby(&self, lobby: &mut Lobby) { todo!("B-b §5.6 expire_lobby") }
    /// The connection numbered `connection` holds its seat now: its QUIC connection is closed
    /// with a code when the seat is taken from it, and its datagrams act for the seat.
    fn bind(&self, link: &Link, id: PlayerId, connection: u64) {
        *link.seat.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, connection));
        if let Some(quic) = &link.quic {
            let mut links = self.links.lock().unwrap_or_else(|e| e.into_inner());
            links.seats.insert(quic.id(), (id, connection));
            links.by_number.insert(connection, quic.clone());
        }
    }

    /// The connection numbered `connection` no longer acts for a seat.
    fn unbind(&self, connection: u64) {
        let mut links = self.links.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(quic) = links.by_number.remove(&connection) {
            links.seats.remove(&quic.id());
        }
    }

    /// Close the QUIC connection numbered `connection` with `close`: the game reads why at
    /// once, with no request of its own in flight.
    pub(crate) fn hang_up(&self, connection: u64, close: Close) {
        let quic = {
            let mut links = self.links.lock().unwrap_or_else(|e| e.into_inner());
            let quic = links.by_number.remove(&connection);
            if let Some(quic) = &quic {
                links.seats.remove(&quic.id());
            }
            quic
        };
        if let Some(quic) = quic {
            quic.close(close.code(), word(close));
        }
    }

    /// The seat a connection's datagrams act for.
    fn seat_of(&self, quic: &romevi_quic::Connection) -> Option<(PlayerId, u64)> {
        self.links
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .seats
            .get(&quic.id())
            .copied()
    }

    fn serve_wire<S: Duplex>(&self, wire: Wire<S>, link: &Link) -> Result<(), Error> { todo!("B-b §4.3 serve_wire") }



    /// A packet that is the server's own (a shot, a vehicle's, a blast claim), handled: none
    /// when it is the resources'.
    fn own_packet(&self, member: &Requester, packet: &[u8]) -> Option<Result<(), Error>> {
        use romevi_session::packet::ToServer;
        Some(match ToServer::decode(packet).ok()? {
            claim @ (ToServer::Explosion(_)
            | ToServer::Projectile(_)
            | ToServer::Fire(_)
            | ToServer::Burning { .. }
            | ToServer::Hooks { .. }) => {
                return self.blast_claim(member, &claim);
            }
            ToServer::Shot {
                seen,
                weapon,
                origin,
                direction,
                hit,
                shooter,
            } => self.shot(member, seen, weapon, (origin, direction), hit, shooter),
            ToServer::Propose {
                reference,
                model,
                position,
                rotation,
                velocity,
                engine,
                body,
                flags,
                seat,
            } => self.propose(
                member,
                reference,
                model,
                romevi_session::entity::Body {
                    position,
                    rotation,
                    velocity,
                    engine,
                    body,
                    flags,
                },
                seat,
            ),
            ToServer::Seat { entity, seat } => self.ask_seat(member, entity, seat),
            ToServer::Leave { entity } => self.left_vehicle(member, entity),
            ToServer::TaskEnded { entity, number } => self.task_ended(member, entity, number),
            ToServer::Take { entity } => self.take_pickup(member, entity),
            ToServer::Street { entities } => self.propose_street(member, &entities),
            ToServer::Appearance { entities } => self.street_appearance(member, &entities),
            _ => return None,
        })
    }

    /// `LISTEN <version>`: the push stream of the seat its connection holds. Everything the
    /// server sends this player on its own goes here as soon as it is ready: the resources'
    /// events and packets (through `resources::Service::listen`), and the world's clock when the
    /// stream opens and every [`CLOCK_EVERY`]. The stream ends when its seat is freed or taken
    /// back on another connection.
    fn serve_listen<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        let mut fields = hello.split_whitespace().skip(1);
        if fields.next() != Some(VERSION) {
            return wire.write("ERROR version");
        }
        if fields.next().is_some() {
            return wire.write("ERROR bad-frame");
        }
        let held = link.seat().filter(|(id, connection)| {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby
                .seats
                .get(id)
                .is_some_and(|seat| seat.connection == *connection && seat.left.is_none())
        });
        let Some((id, connection)) = held else {
            return wire.write("ERROR key");
        };
        // The stream's own channel: the server's orders and the resources' frames both go in.
        let (send, pushed) = std::sync::mpsc::channel();
        if let Ok(mut streams) = self.streams.lock() {
            streams.insert(id, (connection, send.clone()));
        }
        if let Some(service) = self.resources.get() {
            service.listen(id, connection, send)?;
        }
        let result = self.serve_pushes(&mut wire, id, connection, &pushed);
        if let Ok(mut streams) = self.streams.lock()
            && streams
                .get(&id)
                .is_some_and(|(open, _)| *open == connection)
        {
            streams.remove(&id);
        }
        result
    }

    /// The push stream's frames until it ends.
    fn serve_pushes<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        id: PlayerId,
        connection: u64,
        pushed: &std::sync::mpsc::Receiver<resources::Outgoing>,
    ) -> Result<(), Error> {
        use std::sync::mpsc::RecvTimeoutError;
        wire.write("LISTENING")?;
        // The relationship groups resources set, as every game must have them.
        if let Some(relations) = self.relations_event() {
            wire.write(&format!("EVENTS {}", relations.token()?))?;
        }
        let mut clock: Option<Instant> = None;
        let mut sent = None;
        let mut again = false;
        loop {
            // The owner's settings and the player's bucket are read again at least every seat
            // check: a change reaches every game within one, and a bucket's at once (`World`).
            let settings = self.world_settings();
            let features = self.features();
            let (place, stamp) = self.place_of(id);
            if again
                || clock.is_none_or(|at| at.elapsed() >= CLOCK_EVERY)
                || sent != Some((settings, features, stamp))
            {
                if let Some(world) = self.world.get() {
                    let event = world.event_in(settings, &place)?;
                    // What exists in the game (the map, the places) goes with it, as an event
                    // of its own: a game that does not know it ignores it.
                    let features = features.event(world::now())?;
                    wire.write(&format!("EVENTS {} {}", event.token()?, features.token()?))?;
                }
                clock = Some(Instant::now());
                sent = Some((settings, features, stamp));
                again = false;
            }
            let next = pushed.recv_timeout(push::SEAT_CHECK_EVERY);
            match next {
                Ok(resources::Outgoing::Events(tokens)) => {
                    wire.write(&format!("EVENTS {}", tokens.join(" ")))?
                }
                Ok(resources::Outgoing::Packets(bytes)) => {
                    wire.write_with_bytes(&format!("DATA {}", bytes.len()), &bytes)?
                }
                Ok(resources::Outgoing::World) => again = true,
                Err(RecvTimeoutError::Timeout) => {
                    let held = {
                        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                        lobby.seats.get(&id).is_some_and(|seat| {
                            seat.connection == connection && seat.left.is_none()
                        })
                    };
                    if !held {
                        return Ok(());
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            } // B-b stub
        } // B-b stub
    } // B-b stub
    /// What the owner set for every game (population, telemetry), from the convars.
    pub(crate) fn world_settings(&self) -> world::Settings {
        self.convars
            .read()
            .map(|convars| world::Settings::from_convars(&convars))
            .unwrap_or_else(|_| world::Settings::from_convars(&Default::default()))
    }

    /// What exists in every game (the map, the places), from the convars.
    pub(crate) fn features(&self) -> features::Features {
        self.convars
            .read()
            .map(|convars| features::Features::from_convars(&convars))
            .unwrap_or_default()
    }



    fn signed_in(&self, ticket: Option<&str>) -> Result<Option<(u64, String, String)>, Error> { todo!("B-b §6.1 signed_in") }
    fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error> { todo!("B-b §6.2 join") }
    fn resume(&self, frame: &str) -> Result<(Member<'_>, String), Error> { todo!("B-b §6.3 resume") }
    fn request(&self, member: &Member<'_>, frame: &str) -> Result<String, Error> { todo!("B-b §7.3 request") }

    fn state(&self, viewer: Option<PlayerId>) -> Result<String, Error> { todo!("B-b §7.6 state") }

    /// The server's clock, in milliseconds since it started (wrapping): what views carry.
    fn clock(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    /// A game's sync (its player's state, as bytes): checked and kept, and answered with the
    /// view of the players near it. Only after the game reported the current world in free
    /// roam (and, on a server that spawns, after its spawn) is its state taken and others shown
    /// to it; a sample the motion checks refuse is not stored.
    fn sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let started = Instant::now();
        let answer = self.answer_sync(member, bytes);
        self.load
            .count(started, bytes.len(), answer.as_ref().map_or(0, Vec::len));
        answer
    }

    fn answer_sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> { todo!("B-b §9 answer_sync") }
} // B-b stub
impl Lobby { // B-b stub
    fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform> { todo!("B-b §5.2 pose") }
    fn remove(&mut self, id: PlayerId) { todo!("B-b §5.3 remove") }
    fn expire(&mut self, now: Instant) { todo!("B-b §5.4 expire") }

    /// The player's name, for the log.
    fn name(&self, id: PlayerId) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {}", id.get()), |p| p.name.clone())
    }
} // B-b stub
fn key_matches(expected: &str, supplied: &str) -> bool { todo!("B-b §4.6 key_matches") }
#[cfg(test)] impl Lobby { fn rewind_departures(&mut self, by: Duration) { todo!("B-b §5.5 rewind_departures") } }
#[cfg(test)] // B-b stub
mod lobby_tests;
#[cfg(test)]
mod quic_tests;
#[cfg(test)]
mod stream_tests;

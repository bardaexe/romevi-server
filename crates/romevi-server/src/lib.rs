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
//! ([`Shared::serve_stream`]), and players' state comes as datagrams (`datagrams`).
use romevi_quic::{Close, Endpoint, Fingerprint, Identity};
use romevi_session::{
    Duplex, Error, FREE_ROAM, FREE_ROAM_WITHIN, MAX_PLAYERS, MODE, Motion, PLAYER_CEILING,
    PLAYER_ROLE, Player, PlayerId, VERSION, Wire, push, validate_key, validate_name,
};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
#[macro_use]
pub mod log;
pub mod console;
mod resources;
pub use resources::Assets;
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
pub mod accounts;
pub mod auth;
pub mod names;
pub mod ticket;
mod token;
mod validate;
use validate::MotionCheck;
/// Streams served at once (a thread each): a player's control, push and files streams, its voice
/// and its launcher's lease, at the most players the protocol carries, and room for those
/// joining or looking. (Connections are capped by the transport: `romevi_quic::Limits`.)
const MAX_STREAM_WORKERS: usize = 5 * romevi_session::PLAYER_CEILING + 64;
/// The shortest time between two requests the server takes on one control stream or one files
/// stream. A request that comes sooner is not refused: it waits until the gap has passed.
const MIN_REQUEST_GAP: Duration = Duration::from_millis(25);
/// The largest sync a game sends: a full sample, its header and its reports.
const MAX_SYNC: usize = 64
    + romevi_session::state::MAX_ENTRY
    + romevi_session::state::MAX_REPORTS * romevi_session::state::MAX_REPORT_BYTES;
/// How often a push stream carries the world's clock (`romevi:world`).
const CLOCK_EVERY: Duration = Duration::from_secs(60);
/// How long a seat whose connection ended stays, for its game to take it back (`RESUME`). It is
/// the game's own reconnect window: the game never gives up while its seat is kept, and never
/// comes back to find it already freed.
const GRACE: Duration = romevi_session::RECONNECT_WINDOW;

/// How a server is started: where it listens, how many players it seats, and its join key.
pub struct ServerOptions {
    /// The UDP address the QUIC endpoint binds.
    pub listen: SocketAddr,
    /// Player slots, 2 to [`PLAYER_CEILING`].
    pub capacity: usize,
    /// The join key of a server without player accounts: empty (an open server, loopback only)
    /// or 16 to 64 characters. An account server has none (it is cleared).
    pub key: String,
}

/// The server's own record of one seat, kept beside the [`Player`] every game sees.
struct Seat {
    /// The sequence and spacing of this seat's syncs (datagrams).
    datagram: datagrams::Peer,
    /// A resource spawned the player and the game confirmed it.
    spawned: bool,
    /// The launcher lease the game joined with.
    launcher: Option<String>,
    /// The number of the connection holding the seat; 0 while none does.
    connection: u64,
    /// When the holding connection ended: the seat is kept for [`GRACE`] from then.
    left: Option<Instant>,
    /// The world epoch the game last reported in free roam.
    loaded: Option<u64>,
    /// Since when the server waits for the game to reach free roam.
    waiting: Instant,
    /// What judges the motion the game reports.
    motion: MotionCheck,
    /// The model of the player's last accepted sample (0 before any): the first pose of a
    /// spawn shows them in it.
    model: u64,
    /// What this player is sent of the others: its own lock, so views are made side by side.
    viewer: Arc<Mutex<views::Viewer>>,
    /// Health as the server keeps it.
    standing: Standing,
    /// When a sync of this seat was last read.
    heard: Option<Instant>,
    /// The profile a sign-in ticket proved.
    profile: Option<u64>,
    /// That profile's portal account.
    account: Option<String>,
    /// The token that takes the seat back (`RESUME`). Compared in constant time, never logged.
    token: String,
}

impl Seat {
    /// A seat just taken by `JOIN`, held by `connection`.
    fn new(token: String, connection: u64, launcher: Option<String>, now: Instant) -> Self {
        Self {
            datagram: Default::default(),
            spawned: false,
            launcher,
            connection,
            left: None,
            loaded: None,
            waiting: now,
            motion: MotionCheck::default(),
            model: 0,
            viewer: Arc::default(),
            standing: Standing::default(),
            heard: None,
            profile: None,
            account: None,
            token,
        }
    }

    /// The seat starts over on `connection` with `token`, as at `JOIN` save for what stays with
    /// the player (lease, profile, account, health, model). The connection that held it until
    /// now (0 for none) comes back.
    fn restart(&mut self, token: String, connection: u64, now: Instant) -> u64 {
        let mut fresh = Seat::new(token, connection, self.launcher.take(), now);
        fresh.profile = self.profile;
        fresh.model = self.model;
        fresh.account = self.account.take();
        fresh.standing = std::mem::take(&mut self.standing);
        // The checker keeps what it learned of the player, only starting its watch again.
        fresh.motion = std::mem::take(&mut self.motion);
        fresh.motion.restart();
        // The old viewer goes with the old seat: a view still being made for the old
        // connection is made with it, not with this one.
        let old = std::mem::replace(self, fresh);
        old.connection
    }
}

/// A seat changing hands at `RESUME`: whose, and the connection numbers it goes from and to.
struct Handover {
    id: PlayerId,
    from: u64,
    to: u64,
}

/// Everyone on the server: the roster every game sees, the seats behind it, and the shared world.
struct Lobby {
    /// Every seated player, connected or in grace, by id (which is join order).
    players: BTreeMap<PlayerId, Player>,
    /// The seats, with the same keys as `players`.
    seats: BTreeMap<PlayerId, Seat>,
    /// The world the games must report (`LOADED`); this module never changes it.
    world_epoch: u64,
    /// The shared entities and the routing buckets.
    entities: entities::Registry,
    /// The id the next player gets; ids are never reused.
    next_player: u64,
    /// The number the next holding connection gets (never 0).
    next_connection: u64,
    /// Goes up at every change to the roster or to who holds a seat: sent in `STATE` and in
    /// every view's header.
    revision: u64,
}

impl Lobby {
    fn new() -> Self {
        Self {
            players: BTreeMap::new(),
            seats: BTreeMap::new(),
            world_epoch: 0,
            entities: entities::Registry::default(),
            next_player: 1,
            next_connection: 1,
            revision: 0,
        }
    }

    /// A fresh connection number. Numbers wrap but skip 0, which means "no connection".
    fn connect(&mut self) -> u64 {
        let number = self.next_connection;
        self.next_connection = self.next_connection.wrapping_add(1).max(1);
        number
    }
}

/// The server: what the binary and the tests hold. Dropping it closes every connection.
pub struct Server {
    shared: Arc<Shared>,
}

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

/// What every thread of the server shares.
struct Shared {
    /// The name players see; the console may change it.
    public_name: std::sync::RwLock<Option<String>>,
    /// The server's id on the portal, from its license lease.
    portal_id: std::sync::RwLock<Option<String>>,
    /// Players sign in with portal accounts, and there is no join key.
    account_only: AtomicBool,
    /// The world database, once set.
    world: std::sync::OnceLock<world::Service>,
    /// The players' money, once set.
    money: std::sync::OnceLock<money::Store>,
    /// Every seat needs a live launcher lease. Never turned off once on.
    require_launcher: AtomicBool,
    /// The launchers' leases.
    launchers: launcher::Registry,
    /// Why a connection's seat was taken, told on its next request.
    removals: moderation::Pending,
    /// Player slots now; the console may change it.
    capacity: AtomicUsize,
    /// The most slots the license allows.
    slot_limit: AtomicUsize,
    /// What the syncs cost.
    load: Load,
    /// The join key; empty on account servers and open servers.
    key: String,
    /// The QUIC endpoint.
    endpoint: Endpoint,
    /// The server's key: its certificate's fingerprint.
    server_key: Fingerprint,
    /// The connections that hold seats.
    links: Mutex<Links>,
    /// Streams being served now.
    stream_workers: AtomicUsize,
    /// The lobby. Its lock may be held while taking the links', the launchers', a viewer's or
    /// the removals' lock, never the other way round.
    lobby: Mutex<Lobby>,
    /// Profiles and sign-in, once set.
    accounts: std::sync::OnceLock<auth::Auth>,
    /// The resources, once set.
    resources: std::sync::OnceLock<resources::Service>,
    /// The voice relay, once set.
    voice: std::sync::OnceLock<Mutex<voice::Relay>>,
    /// ACEs, principals and the owner.
    permissions: romevi_script::ace::Aces,
    /// What the console lists and completes.
    console: std::sync::RwLock<console::Catalog>,
    /// The server variables.
    convars: romevi_script::Convars,
    /// The folder server.cfg is in.
    config_directory: std::sync::OnceLock<std::path::PathBuf>,
    /// The Discord presence resources set, by player.
    presence: Mutex<BTreeMap<u64, serde_json::Value>>,
    /// The scripts' profile calls to the portal.
    profiles: profiles::Broker,
    /// The running pages' files by hash: what `BLOB` serves.
    blobs: std::sync::RwLock<Arc<BTreeMap<String, Arc<Vec<u8>>>>>,
    /// The resources' fight rules.
    rules: Mutex<fights::Rules>,
    /// Explosions, projectiles and fires.
    blasts: Mutex<blasts::Book>,
    /// The relationship groups.
    relations: Mutex<npcs::Relations>,
    /// Models kept out of the streets, by resource.
    street_models: Mutex<BTreeMap<u64, std::collections::BTreeSet<String>>>,
    /// Each player's push stream channel, with the number of the connection it belongs to.
    streams: Mutex<BTreeMap<PlayerId, (u64, std::sync::mpsc::Sender<resources::Outgoing>)>>,
    /// When the server started: the origin of its clock.
    started: Instant,
    /// The address the endpoint is bound to.
    address: SocketAddr,
}

impl Server {
    /// A server without player accounts, with a new random key of its own.
    pub fn bind(options: ServerOptions) -> io::Result<Self> {
        Self::bind_access(options, false, &fresh_identity()?)
    }

    /// A server whose players sign in with portal accounts, with a new random key of its own.
    pub fn bind_accounts(options: ServerOptions) -> io::Result<Self> {
        Self::bind_accounts_as(options, &fresh_identity()?)
    }

    /// [`Server::bind_accounts`] with the server's own key (kept in `db/profiles.redb`).
    pub fn bind_accounts_as(mut options: ServerOptions, identity: &Identity) -> io::Result<Self> {
        options.key.clear();
        Self::bind_access(options, true, identity)
    }

    /// The checks every server passes before its endpoint opens.
    fn bind_access(
        options: ServerOptions,
        account_only: bool,
        identity: &Identity,
    ) -> io::Result<Self> {
        if !(2..=PLAYER_CEILING).contains(&options.capacity) {
            return Err(invalid(&format!(
                "capacity must be 2 to {PLAYER_CEILING} players, not {}",
                options.capacity
            )));
        }
        if validate_key(&options.key).is_err() {
            return Err(invalid("invalid server key"));
        }
        // An open server (no key, no accounts) is for this PC only.
        if !account_only
            && options.key.is_empty()
            && !options.listen.ip().to_canonical().is_loopback()
        {
            return Err(invalid(
                "a server without accounts that others can reach needs a key of 16 to 64 characters",
            ));
        }
        let endpoint = Endpoint::server(options.listen, identity, romevi_quic::Config::server())?;
        Ok(Self::on(
            options,
            account_only,
            endpoint,
            identity.fingerprint(),
        ))
    }

    /// A server (no accounts) on an in-memory link: a test's lossy network.
    #[cfg(test)]
    pub(crate) fn bind_on(options: ServerOptions, link: romevi_quic::MemoryLink) -> Self {
        let identity = fresh_identity().expect("a server key");
        let endpoint =
            Endpoint::server_on(link, &identity, romevi_quic::Config::server()).expect("endpoint");
        Self::on(options, false, endpoint, identity.fingerprint())
    }

    /// The server's state before anything is served.
    fn on(
        options: ServerOptions,
        account_only: bool,
        endpoint: Endpoint,
        server_key: Fingerprint,
    ) -> Self {
        let address = endpoint.local_addr().unwrap_or(options.listen);
        let shared = Shared {
            public_name: Default::default(),
            portal_id: Default::default(),
            account_only: AtomicBool::new(account_only),
            world: Default::default(),
            money: Default::default(),
            // Account servers want the launcher from the start.
            require_launcher: AtomicBool::new(account_only),
            launchers: Default::default(),
            removals: Default::default(),
            capacity: AtomicUsize::new(options.capacity),
            slot_limit: AtomicUsize::new(MAX_PLAYERS),
            load: Load::default(),
            key: options.key,
            endpoint,
            server_key,
            links: Default::default(),
            stream_workers: AtomicUsize::new(0),
            lobby: Mutex::new(Lobby::new()),
            accounts: Default::default(),
            resources: Default::default(),
            voice: Default::default(),
            permissions: Default::default(),
            console: Default::default(),
            convars: Default::default(),
            config_directory: Default::default(),
            presence: Default::default(),
            profiles: Default::default(),
            blobs: Default::default(),
            rules: Default::default(),
            blasts: Default::default(),
            relations: Default::default(),
            street_models: Default::default(),
            streams: Default::default(),
            started: Instant::now(),
            address,
        };
        Self {
            shared: Arc::new(shared),
        }
    }

    /// Profiles and sign-in. They learn the server's key first, so a ticket made for another
    /// server is refused. Only the first call counts.
    pub fn set_accounts(&self, accounts: auth::Auth) {
        accounts.set_server_key(&self.shared.server_key.to_string());
        let _ = self.shared.accounts.set(accounts);
    }

    /// From now on every seat needs a live launcher lease; there is no way back.
    pub fn require_launcher(&self) {
        self.shared.require_launcher.store(true, Ordering::Release);
    }

    /// The shared world and the players' money, both in the database at `path`.
    pub fn set_world(&self, path: &std::path::Path, weather: Option<u32>) -> anyhow::Result<()> {
        let world = world::Service::open(path, weather)?;
        if self.shared.world.set(world).is_err() {
            anyhow::bail!("the shared world is already configured");
        }
        let money = money::Store::open(path)?;
        if self.shared.money.set(money).is_err() {
            anyhow::bail!("the money store is already configured");
        }
        Ok(())
    }

    /// The UDP address the server listens on (the real port when it was asked for port 0).
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.shared.endpoint.local_addr()
    }

    /// The server's key: what the portal lists and games pin.
    pub fn server_key(&self) -> Fingerprint {
        self.shared.server_key
    }

    /// What closes every connection when the server stops ([`Closer::close`]).
    pub fn closer(&self) -> Closer {
        Closer(self.shared.endpoint.clone())
    }

    /// Serve until the endpoint is closed.
    pub fn run(&self) -> io::Result<()> {
        if self.shared.account_only.load(Ordering::Acquire) && self.shared.accounts.get().is_none()
        {
            return Err(invalid("account access needs an accounts database"));
        }
        datagrams::start(&self.shared)?;
        accept(&self.shared)
    }

    /// Serve connections on threads of their own (tests).
    #[cfg(test)]
    pub(crate) fn serve_in_background(&self) {
        datagrams::start(&self.shared).expect("the state thread");
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || accept(&shared));
    }
}

/// An `InvalidInput` error: options or setup the server cannot start with.
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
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

/// Take QUIC connections one after another, each served on a thread of its own, until the
/// endpoint stops.
fn accept(shared: &Arc<Shared>) -> io::Result<()> {
    loop {
        match shared.endpoint.accept(None) {
            Ok(quic) => {
                let serving = Arc::clone(shared);
                let started = thread::Builder::new()
                    .name("romevi-connection".into())
                    .spawn(move || serve_connection(&serving, quic));
                if let Err(error) = started {
                    error!("server", "could not start a connection's thread: {error}");
                }
            }
            Err(error)
                if romevi_quic::Reason::of(&error) == Some(&romevi_quic::Reason::Stopped) =>
            {
                return Ok(());
            }
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {}
            Err(error) => return Err(error),
        }
    }
}

/// One stream counted in [`Shared::stream_workers`] for as long as this lives, however its
/// serving ends.
struct StreamSlot(Arc<Shared>);

impl StreamSlot {
    /// A slot, unless [`MAX_STREAM_WORKERS`] streams are served already. The count goes up
    /// first, so two streams racing for the last slot cannot both get it; a refused one gives
    /// its count back as it is dropped.
    fn take(shared: &Arc<Shared>) -> Option<Self> {
        let before = shared.stream_workers.fetch_add(1, Ordering::AcqRel);
        let slot = Self(Arc::clone(shared));
        (before < MAX_STREAM_WORKERS).then_some(slot)
    }
}

impl Drop for StreamSlot {
    fn drop(&mut self) {
        self.0.stream_workers.fetch_sub(1, Ordering::AcqRel);
    }
}

/// One QUIC connection: its streams until it ends, each on a thread of its own, all sharing
/// one [`Link`].
fn serve_connection(shared: &Arc<Shared>, quic: romevi_quic::Connection) {
    let link = Arc::new(Link::new(Some(quic.clone())));
    while let Ok(stream) = quic.accept_bi(None) {
        // Over the limit: the stream is dropped, which ends it; the connection stays.
        let Some(slot) = StreamSlot::take(shared) else {
            continue;
        };
        let link = Arc::clone(&link);
        let started = thread::Builder::new()
            .name("romevi-stream".into())
            .spawn(move || {
                let served = Wire::over(stream)
                    .map_err(Error::from)
                    .and_then(|wire| slot.0.serve_wire(wire, &link));
                if let Err(error) = served
                    && !ordinary_end(&error)
                {
                    debug!("player", "a stream ended: {error}");
                }
                drop(slot);
            });
        if let Err(error) = started {
            error!("server", "could not start a stream's thread: {error}");
        }
    }
}

/// The ways a stream ends every day: the other side left, went quiet or lost its connection.
fn ordinary_end(error: &Error) -> bool {
    matches!(error, Error::Io(error) if matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::TimedOut | io::ErrorKind::ConnectionReset
    ))
}

/// A connection's files stream, open while this is kept.
struct FilesOpen<'a>(&'a Link);

impl Drop for FilesOpen<'_> {
    fn drop(&mut self) {
        self.0.files.store(false, Ordering::Release);
    }
}

/// A seat held by one control stream, from `JOIN` or `RESUME` until the stream ends: dropping it
/// lets the seat go (kept for [`GRACE`], or freed at once when its lease is gone).
struct Member<'a> {
    shared: &'a Shared,
    id: PlayerId,
    /// The number of the connection holding the seat.
    connection: u64,
}

impl Drop for Member<'_> {
    fn drop(&mut self) {
        let shared = self.shared;
        shared.unbind(self.connection);
        let mut lobby = shared.lobby.lock().unwrap_or_else(|e| e.into_inner());
        shared.removals.forget(self.connection);
        let Some(seat) = lobby.seats.get(&self.id) else {
            return;
        };
        // Taken back on another connection: that one holds it now.
        if seat.connection != self.connection {
            return;
        }
        if shared.requires_launcher() && !shared.lease_live(seat) {
            info!(
                "player",
                "{} (player {}) left: their launcher closed",
                lobby.name(self.id),
                self.id.get()
            );
            lobby.remove(self.id);
            return;
        }
        if let Some(seat) = lobby.seats.get_mut(&self.id) {
            seat.left = Some(Instant::now());
            seat.connection = 0;
        }
        if let Some(player) = lobby.players.get_mut(&self.id) {
            player.motion = None;
        }
        lobby.revision += 1;
        debug!(
            "player",
            "{} (player {}) lost their connection; the seat is kept {} s",
            lobby.name(self.id),
            self.id.get(),
            GRACE.as_secs()
        );
    }
}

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

/// Who is asking (a datagram, a packet, a files request), without owning the seat.
struct Requester {
    id: PlayerId,
    /// The number of the connection the request came on.
    connection: u64,
}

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

/// One answer on a files stream.
enum FilesAnswer {
    /// A line.
    Line(String),
    /// `DATA` and a piece of a file.
    Piece(Arc<Vec<u8>>, std::ops::Range<usize>),
}

/// What a push stream last sent of the world, to know when to send it again.
#[derive(Default)]
struct WorldSent {
    /// When it was last sent.
    at: Option<Instant>,
    /// The owner's settings, the features and the player's place it was sent for.
    with: Option<(world::Settings, features::Features, (u32, u64))>,
    /// Something changed that the read above does not see: send it again.
    stale: bool,
}

/// Wait until [`MIN_REQUEST_GAP`] has passed since `last`, then take the request now.
fn keep_gap(last: &mut Instant) {
    let due = *last + MIN_REQUEST_GAP;
    let now = Instant::now();
    if now < due {
        thread::sleep(due - now);
    }
    *last = Instant::now();
}

/// The `ERROR` line of `error`.
fn refusal(error: &Error) -> String {
    format!("ERROR {}", error.code())
}

impl Shared {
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

    /// Whether a player enters the world only once a resource spawned them: on an account
    /// server, and on any server running resources.
    fn requires_spawn(&self) -> bool {
        self.account_only.load(Ordering::Acquire) || self.resources.get().is_some()
    }

    /// Every seat needs a live launcher lease.
    fn requires_launcher(&self) -> bool {
        self.require_launcher.load(Ordering::Acquire)
    }

    /// The seat's launcher lease is live (and was opened for its profile).
    fn lease_live(&self, seat: &Seat) -> bool {
        seat.launcher
            .as_deref()
            .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
    }

    /// Free what should not be kept any more: seats past their grace time, games that never
    /// reached free roam, and (when the launcher is required) seats without a live lease.
    /// Called with the lobby's lock held, before seats are looked at.
    fn expire_lobby(&self, lobby: &mut Lobby) {
        let now = Instant::now();
        lobby.expire(now);
        let stuck: Vec<(PlayerId, u64)> = lobby
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.left.is_none()
                    && seat.loaded.is_none()
                    && now.saturating_duration_since(seat.waiting) >= FREE_ROAM_WITHIN
            })
            .map(|(id, seat)| (*id, seat.connection))
            .collect();
        for (id, connection) in stuck {
            warn!(
                "player",
                "{} did not reach free roam within {} minutes: removed (player {})",
                lobby.name(id),
                FREE_ROAM_WITHIN.as_secs() / 60,
                id.get()
            );
            self.removals.remove(connection, moderation::Removal::Story);
            self.hang_up(connection, Close::Story);
            lobby.remove(id);
        }
        if self.requires_launcher() {
            let unleased: Vec<(PlayerId, u64)> = lobby
                .seats
                .iter()
                .filter(|(_, seat)| !self.lease_live(seat))
                .map(|(id, seat)| (*id, seat.connection))
                .collect();
            for (id, connection) in unleased {
                info!(
                    "player",
                    "{} (player {}) left: their launcher closed",
                    lobby.name(id),
                    id.get()
                );
                self.hang_up(connection, Close::Launcher);
                lobby.remove(id);
            }
        }
    }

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

    /// A stream: its first line, then the conversation it names.
    fn serve_wire<S: Duplex>(&self, mut wire: Wire<S>, link: &Link) -> Result<(), Error> {
        let hello = wire.read()?;
        self.serve_stream(wire, &hello, link)
    }

    /// The conversation a stream's first line (`hello`) names.
    fn serve_stream<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        if hello == "PUBLIC 1" {
            let facts = romevi_session::discovery::encode(&self.public_info()?)?;
            return wire.write(&format!("SERVER 1 {facts}"));
        }
        match hello.split_whitespace().next() {
            Some("LAUNCHER") => self.serve_launcher(wire, hello),
            Some("VOICEJOIN") => self.serve_voice(wire, hello, link),
            Some("LISTEN") => self.serve_listen(wire, hello, link),
            Some("FILES") => self.serve_files(wire, hello, link),
            Some("INSPECT") => {
                let answer = self.authenticate(hello).and_then(|()| self.state(None));
                match answer {
                    Ok(roster) => wire.write(&roster),
                    Err(error) => wire.write(&refusal(&error)),
                }
            }
            Some("AUTH") => match self.accounts.get() {
                Some(accounts) => wire.write(&accounts.answer(hello)),
                None => wire.write("ERROR accounts-off"),
            },
            _ => self.serve_session(wire, hello, link),
        }
    }

    /// `INSPECT <version> <key>`: may this stream read the roster? (`-` is the empty key.)
    fn authenticate(&self, frame: &str) -> Result<(), Error> {
        let words: Vec<&str> = frame.split_whitespace().collect();
        let presented = match words.as_slice() {
            ["INSPECT", ours, key] if *ours == VERSION => *key,
            ["INSPECT", ours, ..] if *ours == VERSION => return Err(Error::BadFrame),
            ["INSPECT", ..] => return Err(Error::Version),
            _ => return Err(Error::BadFrame),
        };
        key_matches(&self.key, unspelled(presented))
            .then_some(())
            .ok_or(Error::Key)
    }

    /// A game's control stream: `JOIN` or `RESUME` first, then its requests until it ends.
    fn serve_session<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        if link.control.swap(true, Ordering::AcqRel) {
            return wire.write("ERROR bad-frame");
        }
        let taken = if hello.split_whitespace().next() == Some("RESUME") {
            self.resume(hello)
        } else {
            self.join(hello)
        };
        let (member, token) = match taken {
            Ok(taken) => taken,
            Err(error) => {
                // The connection may try again.
                link.control.store(false, Ordering::Release);
                return wire.write(&refusal(&error));
            }
        };
        // Bound before the answer: the game may open its other streams as soon as it reads it.
        self.bind(link, member.id, member.connection);
        wire.write(&format!("JOINED {} {token}", member.id.get()))?;
        // Whatever ends the requests, the member is dropped on the way out.
        self.serve_requests(&mut wire, &member)
    }

    /// The requests of a control stream whose seat `member` holds.
    fn serve_requests<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        member: &Member<'_>,
    ) -> Result<(), Error> {
        let mut last = Instant::now();
        loop {
            let frame = wire.read_next()?;
            if let Some(removed) = self.removals.take(member.connection) {
                return wire.write(&refusal(&removed));
            }
            keep_gap(&mut last);
            if self.requires_launcher() {
                let live = {
                    let lobby = self.lobby.lock().map_err(|_| Error::Launcher)?;
                    lobby
                        .seats
                        .get(&member.id)
                        .is_some_and(|seat| self.lease_live(seat))
                };
                if !live {
                    wire.write("ERROR launcher")?;
                    self.hang_up(member.connection, Close::Launcher);
                    return Ok(());
                }
            }
            if !self.holds_seat(member.id, member.connection) {
                return Ok(());
            }
            if frame.split_whitespace().next() == Some("PUSH") {
                if !self.take_push(wire, member, &frame)? {
                    return Ok(());
                }
                continue;
            }
            let answer = self.request(member, &frame);
            wire.write(&answer.unwrap_or_else(|error| refusal(&error)))?;
        }
    }

    /// `PUSH <length>` and its bytes, answered. False when the stream must end (what follows the
    /// frame cannot be read as frames).
    fn take_push<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        member: &Member<'_>,
        frame: &str,
    ) -> Result<bool, Error> {
        let mut fields = frame.split_whitespace().skip(1);
        let length = fields.next().and_then(|field| field.parse::<usize>().ok());
        let Some(length) =
            length.filter(|length| (1..=romevi_session::packet::MAX_PACKET).contains(length))
        else {
            wire.write("ERROR bad-frame")?;
            return Ok(false);
        };
        if fields.next().is_some() {
            wire.write("ERROR bad-frame")?;
            return Ok(false);
        }
        let packet = wire.read_bytes(length)?;
        let asking = Requester {
            id: member.id,
            connection: member.connection,
        };
        let handled = match self.own_packet(&asking, &packet) {
            Some(handled) => handled,
            None => match self.resources.get() {
                Some(service) => service.push(member.id, member.connection, packet),
                None => Err(Error::Resource),
            },
        };
        match handled {
            Ok(()) => wire.write("OK")?,
            Err(error) => wire.write(&refusal(&error))?,
        }
        Ok(true)
    }

    /// Whether the connection numbered `connection` still holds `id`'s seat.
    fn holds_seat(&self, id: PlayerId, connection: u64) -> bool {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .seats
            .get(&id)
            .is_some_and(|seat| seat.connection == connection)
    }

    /// One control-stream request of `member`.
    fn request(&self, member: &Member<'_>, frame: &str) -> Result<String, Error> {
        self.request_for(
            &Requester {
                id: member.id,
                connection: member.connection,
            },
            frame,
        )
    }

    /// Whether `asking`'s connection still acts for its seat: it holds it, the seat has not
    /// ended, and (when required) its lease is live.
    fn acts_for(&self, asking: &Requester) -> Result<(), Error> {
        let lobby = self.lobby.lock().map_err(|_| Error::Key)?;
        let seat = lobby
            .seats
            .get(&asking.id)
            .filter(|seat| seat.connection == asking.connection && seat.left.is_none())
            .ok_or(Error::Key)?;
        if self.requires_launcher() && !self.lease_live(seat) {
            return Err(Error::Launcher);
        }
        Ok(())
    }

    /// One control-stream request: the answer line.
    fn request_for(&self, asking: &Requester, frame: &str) -> Result<String, Error> {
        self.acts_for(asking)?;
        let mut fields = frame.split_whitespace();
        let first = fields.next();
        if matches!(first, Some("RESOURCES" | "EVENT")) {
            return match self.resources.get() {
                Some(service) => service.frame(asking.id, asking.connection, frame),
                None if frame == "RESOURCES" => Ok("RESOURCES 0".to_owned()),
                None => Err(Error::Resource),
            };
        }
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        match first {
            Some("POLL") if fields.next().is_none() => Ok(self.encode_state(&lobby)),
            Some("LOADED") => {
                let epoch: u64 = fields
                    .next()
                    .and_then(|field| field.parse().ok())
                    .ok_or(Error::BadFrame)?;
                if fields.next() != Some(FREE_ROAM) {
                    debug!(
                        "player",
                        "player {} reported its world without free roam",
                        asking.id.get()
                    );
                    return Err(Error::Story);
                }
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                // A report for an older world changes nothing.
                if epoch == lobby.world_epoch {
                    let name = lobby.name(asking.id);
                    if let Some(seat) = lobby.seats.get_mut(&asking.id) {
                        if seat.loaded.is_none() {
                            info!(
                                "player",
                                "{name} (player {}) is in free roam",
                                asking.id.get()
                            );
                        }
                        seat.loaded = Some(epoch);
                    }
                }
                Ok("OK".to_owned())
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// The roster: who is on the server.
    fn state(&self, viewer: Option<PlayerId>) -> Result<String, Error> {
        // Everyone reads the same roster; what differs per player travels in views.
        let _ = viewer;
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.encode_state(&lobby))
    }

    /// `STATE <mode> <revision> <world epoch> <capacity>` and ` <id>:<role>:<name>` for every
    /// player, in id order, seats in grace included.
    fn encode_state(&self, lobby: &Lobby) -> String {
        use std::fmt::Write as _;
        let mut line = format!(
            "STATE {MODE} {} {} {}",
            lobby.revision,
            lobby.world_epoch,
            self.capacity.load(Ordering::Acquire)
        );
        for player in lobby.players.values() {
            let _ = write!(line, " {}:{PLAYER_ROLE}:{}", player.id.get(), player.name);
        }
        line
    }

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

    /// The push stream of the seat `(id, connection)`: `LISTENING`, the relationship groups,
    /// then the world's event whenever it is due and everything that comes on `pushed`, until
    /// the seat is no longer this connection's or the channel closes.
    fn serve_pushes<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        id: PlayerId,
        connection: u64,
        pushed: &std::sync::mpsc::Receiver<resources::Outgoing>,
    ) -> Result<(), Error> {
        use resources::Outgoing;
        use std::sync::mpsc::RecvTimeoutError;
        wire.write("LISTENING")?;
        if let Some(groups) = self.relations_event() {
            wire.write(&format!("EVENTS {}", groups.token()?))?;
        }
        let mut world = WorldSent::default();
        loop {
            self.push_world(wire, id, &mut world)?;
            match pushed.recv_timeout(push::SEAT_CHECK_EVERY) {
                Ok(Outgoing::Events(tokens)) => {
                    wire.write(&format!("EVENTS {}", tokens.join(" ")))?;
                }
                Ok(Outgoing::Packets(bytes)) => {
                    wire.write_with_bytes(&format!("DATA {}", bytes.len()), &bytes)?;
                }
                // Sent at the top of the loop, at once.
                Ok(Outgoing::World) => world.stale = true,
                Err(RecvTimeoutError::Timeout) => {
                    let still = {
                        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                        lobby.seats.get(&id).is_some_and(|seat| {
                            seat.connection == connection && seat.left.is_none()
                        })
                    };
                    if !still {
                        return Ok(());
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }

    /// The world's event and the features' on `id`'s push stream, when they are due: never sent,
    /// [`CLOCK_EVERY`] since the last time, marked stale, or the settings, the features or the
    /// player's place changed. Without a world service nothing is written.
    fn push_world<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        id: PlayerId,
        sent: &mut WorldSent,
    ) -> Result<(), Error> {
        let settings = self.world_settings();
        let features = self.features();
        let (place, stamp) = self.place_of(id);
        let now = (settings, features, stamp);
        let due = sent.stale
            || sent.with != Some(now)
            || sent.at.is_none_or(|at| at.elapsed() >= CLOCK_EVERY);
        if !due {
            return Ok(());
        }
        if let Some(world) = self.world.get() {
            let event = world.event_in(settings, &place)?;
            let present = features.event(world::now())?;
            wire.write(&format!("EVENTS {} {}", event.token()?, present.token()?))?;
        }
        *sent = WorldSent {
            at: Some(Instant::now()),
            with: Some(now),
            stale: false,
        };
        Ok(())
    }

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

    /// `FILES <version>`: the files stream of the seat its connection holds, one a connection
    /// at a time, sent after every other stream.
    fn serve_files<S: Duplex>(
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
        let Some((id, connection)) = link.seat() else {
            return wire.write("ERROR key");
        };
        let asking = Requester { id, connection };
        if let Err(error) = self.acts_for(&asking) {
            return wire.write(&refusal(&error));
        }
        if link.files.swap(true, Ordering::AcqRel) {
            return wire.write("ERROR bad-frame");
        }
        let _open = FilesOpen(link);
        wire.set_priority(romevi_session::files::PRIORITY);
        wire.write("FILES")?;
        let mut last = Instant::now();
        loop {
            let frame = wire.read_next()?;
            keep_gap(&mut last);
            match self.files_request(&asking, &frame) {
                Ok(FilesAnswer::Line(line)) => wire.write(&line)?,
                Ok(FilesAnswer::Piece(file, range)) => {
                    wire.write_with_bytes(&format!("DATA {}", range.len()), &file[range])?;
                }
                Err(error @ Error::Io(_)) => return Err(error),
                // The seat is no longer this connection's: nothing more for it here.
                Err(error @ (Error::Key | Error::Launcher)) => {
                    return wire.write(&refusal(&error));
                }
                Err(error) => wire.write(&refusal(&error))?,
            }
        }
    }

    /// One request of a files stream.
    fn files_request(&self, asking: &Requester, frame: &str) -> Result<FilesAnswer, Error> {
        match frame.split_whitespace().next() {
            Some("BLOB") => {
                self.acts_for(asking)?;
                let (file, range) = self.blob(frame)?;
                Ok(FilesAnswer::Piece(file, range))
            }
            Some("UI") => {
                self.acts_for(asking)?;
                let service = self.resources.get().ok_or(Error::Resource)?;
                Ok(FilesAnswer::Line(service.frame(
                    asking.id,
                    asking.connection,
                    frame,
                )?))
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// `BLOB <hash> <offset>`: the running page file with that hash, and the piece of it from
    /// `offset` (at most `BLOB_CHUNK` bytes).
    fn blob(&self, frame: &str) -> Result<(Arc<Vec<u8>>, std::ops::Range<usize>), Error> {
        let mut fields = frame.split_whitespace().skip(1);
        let hash = fields.next().ok_or(Error::BadFrame)?;
        let offset: usize = fields
            .next()
            .and_then(|field| field.parse().ok())
            .ok_or(Error::BadFrame)?;
        romevi_session::resource::validate_hash(hash)?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let file = self
            .blobs
            .read()
            .map_err(|_| Error::Resource)?
            .get(hash)
            .cloned()
            .ok_or(Error::Resource)?;
        if offset > file.len() {
            return Err(Error::BadFrame);
        }
        let end = file
            .len()
            .min(offset + romevi_session::resource::ui::BLOB_CHUNK);
        Ok((file, offset..end))
    }

    /// What a launcher's sign-in ticket proves: the profile's id, its name and its portal
    /// account. Without accounts (or without a ticket) nothing is checked.
    fn signed_in(&self, ticket: Option<&str>) -> Result<Option<(u64, String, String)>, Error> {
        let (Some(ticket), Some(accounts)) = (ticket, self.accounts.get()) else {
            return Ok(None);
        };
        let store = accounts.store();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let profile = store
            .ticket_key()
            .ok()
            .and_then(|key| key.check(ticket, now).ok())
            .and_then(|id| store.profile(id).ok().flatten())
            .ok_or(Error::Ticket)?;
        if store.is_banned(profile.id).map_err(|_| Error::Ticket)? {
            return Err(Error::Banned);
        }
        Ok(Some((profile.id, profile.name, profile.account)))
    }

    /// `JOIN <version> guest <name> <key> [ticket] [lease]`: a new seat, and its resume token.
    fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let mut fields = frame.split_whitespace();
        if fields.next() != Some("JOIN") {
            return Err(Error::BadFrame);
        }
        if fields.next() != Some(VERSION) {
            return Err(Error::Version);
        }
        if fields.next() != Some(PLAYER_ROLE) {
            return Err(Error::BadFrame);
        }
        let name = fields.next().ok_or(Error::BadFrame)?;
        validate_name(name).map_err(|_| Error::Name)?;
        let key = fields.next().ok_or(Error::BadFrame)?;
        // A lease is told from a ticket by its prefix; a ticket comes first.
        let (ticket, lease) = match fields.next() {
            None => (None, None),
            Some(lease) if lease.starts_with("l1.") => (None, Some(lease)),
            Some(ticket) => (Some(ticket), fields.next()),
        };
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let key = if key == "-" { "" } else { key };
        if !self.account_only.load(Ordering::Acquire) && !key_matches(&self.key, key) {
            return Err(Error::Key);
        }
        let signed = self.signed_in(ticket)?;
        let profile = signed.as_ref().map(|(id, _, _)| *id);
        self.authorize_profile(profile)?;
        if self.requires_launcher() {
            let lease = lease.ok_or(Error::Launcher)?;
            if !self.launchers.valid(lease, profile) {
                return Err(Error::Launcher);
            }
        }
        let shown = signed
            .as_ref()
            .map(|(_, name, _)| name.as_str())
            .filter(|name| validate_name(name).is_ok())
            .unwrap_or(name)
            .to_owned();
        let account = signed.map(|(_, _, account)| account);

        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        if let Some(profile) = profile
            && lobby
                .seats
                .values()
                .any(|seat| seat.profile == Some(profile))
        {
            return Err(Error::Ticket);
        }
        let capacity = self.capacity.load(Ordering::Acquire);
        if lobby.players.len() >= capacity {
            return Err(Error::Full);
        }
        // Player ids stay below entity ids.
        let number = lobby.next_player;
        if number >= u64::from(romevi_session::entity::ENTITY_BASE) {
            return Err(Error::Full);
        }
        let following = number.checked_add(1).ok_or(Error::Full)?;
        let id = PlayerId::new(number);
        if let Some(lease) = lease {
            self.launchers
                .bind(lease, id)
                .map_err(|_| Error::Launcher)?;
        }
        lobby.next_player = following;
        lobby.players.insert(
            id,
            Player {
                id,
                name: shown.clone(),
                motion: None,
            },
        );
        let token = token::issue();
        let connection = lobby.connect();
        let mut seat = Seat::new(
            token.clone(),
            connection,
            lease.map(str::to_owned),
            Instant::now(),
        );
        seat.profile = profile;
        seat.account = account.clone();
        lobby.seats.insert(id, seat);
        lobby.revision += 1;
        let signed_as = account
            .as_deref()
            .map(|account| format!(", portal account {account}"))
            .unwrap_or_default();
        info!(
            "player",
            "{shown} joined as player {} ({}/{capacity} players{signed_as})",
            id.get(),
            lobby.players.len()
        );
        drop(lobby);
        if let Some(account) = &account {
            self.money_seen(account);
        }
        Ok((
            Member {
                shared: self,
                id,
                connection,
            },
            token,
        ))
    }

    /// `RESUME <version> <token>`: the seat the token names, taken back on a new connection.
    /// The player id stays; the token is replaced.
    fn resume(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let presented = resume_token(frame)?;
        let (handover, renewed) = {
            let mut guard = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            self.expire_lobby(&mut guard);
            let lobby = &mut *guard;
            let id = seat_by_token(lobby, presented).ok_or(Error::Key)?;
            let lease_ok = lobby
                .seats
                .get(&id)
                .is_some_and(|seat| !self.requires_launcher() || self.lease_live(seat));
            if !lease_ok {
                return Err(Error::Launcher);
            }
            let renewed = token::issue();
            let to = lobby.connect();
            let from = lobby
                .seats
                .get_mut(&id)
                .map_or(0, |seat| seat.restart(renewed.clone(), to, Instant::now()));
            let handover = Handover { id, from, to };
            lobby.retake(&handover);
            (handover, renewed)
        };
        // The connection that still held it (if any) is let go once the lobby is free again.
        if handover.from != 0 {
            self.hang_up(handover.from, Close::Replaced);
        }
        let member = Member {
            shared: self,
            id: handover.id,
            connection: handover.to,
        };
        Ok((member, renewed))
    }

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

    /// [`Shared::sync`]'s work: the sync read and judged under the lobby's lock, the view made
    /// after it under the viewer's own lock, and what happened told last.
    fn answer_sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        use romevi_session::{Transform, action, entity::Kind};
        let id = member.id;
        if self.requires_launcher() {
            let lobby = self.lobby.lock().map_err(|_| Error::Launcher)?;
            if !lobby
                .seats
                .get(&id)
                .is_some_and(|seat| self.lease_live(seat))
            {
                return Err(Error::Launcher);
            }
        }
        let now = Instant::now();
        let clock = self.clock();
        let requires_spawn = self.requires_spawn();
        let mut guard = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let since = Instant::now();
        self.expire_lobby(&mut guard);
        let lobby = &mut *guard;
        let epoch = lobby.world_epoch;
        let seat = lobby
            .seats
            .get_mut(&id)
            .filter(|seat| seat.connection == member.connection && seat.left.is_none())
            .ok_or(Error::Key)?;
        let sync = seat
            .viewer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(bytes)?;
        seat.heard = Some(now);
        let in_world = seat.loaded == Some(epoch) && (!requires_spawn || seat.spawned);
        let current = sync.epoch == epoch;
        let transform = sync
            .sample
            .map(|sample| sample.unpack())
            .transpose()?
            .map(validate::sanitize);
        let motion = Motion {
            sequence: sync.sequence,
            transform,
        };
        let player = lobby.players.get_mut(&id).ok_or(Error::BadFrame)?;
        let newer = player.motion.is_none_or(|old| motion.is_newer_than(old));
        // The checker remembers what it accepts: it is asked only when all else holds.
        let accepted = newer && current && in_world && seat.motion.accept(transform, now);
        let mut happenings = Vec::new();
        let mut death = None;
        if accepted {
            player.motion = Some(motion);
            if let Some(pose) = transform {
                seat.model = pose.model();
                death = seat.standing.observe(pose, now, clock);
            }
            let in_vehicle = transform
                .is_some_and(|pose| pose.ride().is_some() || pose.action().has(action::IN_VEHICLE));
            if let Some((entity, seat)) = lobby.entities.observe(id, in_vehicle, now) {
                happenings.push(entities::Happening::Left {
                    player: id,
                    entity,
                    seat,
                });
            }
        }
        let seeing = in_world && current;
        if seeing {
            for report in &sync.reports {
                let was = lobby.entities.destroyed(report.id);
                if !lobby.entities.report(id, sync.sequence, report) {
                    continue;
                }
                lobby.entities.remember(report.id, clock);
                if was || !lobby.entities.destroyed(report.id) {
                    continue;
                }
                let Some(entity) = lobby.entities.get(report.id) else {
                    continue;
                };
                happenings.push(if entity.kind == Kind::Ped {
                    let (killer, weapon) = npcs::credited(&entity.life, now);
                    entities::Happening::Died {
                        entity: report.id,
                        killer,
                        weapon,
                    }
                } else {
                    entities::Happening::Destroyed { entity: report.id }
                });
            }
        }
        happenings.extend(self.maintain_entities(lobby, now));

        let at = if seeing { lobby.pose(id) } else { None };
        let bucket = lobby.entities.routing.bucket_of(id);
        let others: Vec<(PlayerId, Option<Transform>)> = lobby
            .players
            .values()
            .filter(|other| other.id != id && lobby.entities.routing.bucket_of(other.id) == bucket)
            .map(|other| {
                let pose = other.motion.and_then(|motion| motion.transform);
                let shown = pose.map(|pose| match lobby.seats.get(&other.id) {
                    Some(seat) => seat.standing.apply(pose),
                    None => pose,
                });
                (other.id, shown)
            })
            .collect();
        let header = views::Header {
            time: clock,
            revision: lobby.revision,
            epoch,
        };
        let candidates = views::candidates(id, at, &lobby.entities);
        let viewer = Arc::clone(&lobby.seats.get(&id).ok_or(Error::Key)?.viewer);
        drop(guard);
        self.load.held(since);
        let view = viewer.lock().unwrap_or_else(|e| e.into_inner()).view_of(
            at,
            (&others, &candidates),
            header,
            sync.ack,
        );
        if !happenings.is_empty() {
            let mut decisions = referee::Decisions::default();
            driving::told(happenings, &mut decisions);
            self.send(decisions);
        }
        if let Some(death) = death {
            self.reported_death(id, death);
        }
        self.exposure(id);
        Ok(view)
    }
}

impl Lobby {
    /// The player's last accepted transform.
    fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform> {
        self.players.get(&id)?.motion?.transform
    }

    /// A resource took `id` out of the world until their game confirms a spawn again: their
    /// motion is gone and the movement check starts over. The seat keeps their model.
    fn despawned(&mut self, id: PlayerId) {
        if let Some(seat) = self.seats.get_mut(&id) {
            seat.spawned = false;
            seat.motion.restart();
        }
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = None;
        }
    }

    /// A confirmed spawn puts `id` at `spawn` if they are out of the world: their first pose,
    /// in the model of their last accepted sample, so the other games make them in it at once.
    /// One already in the world stays where they are. False when the movement check refuses the
    /// place or the seat is gone.
    fn placed(&mut self, id: PlayerId, spawn: romevi_session::Transform) -> bool {
        let Some(seat) = self.seats.get_mut(&id) else {
            return false;
        };
        if seat.spawned {
            return true;
        }
        if !seat.motion.authorize_teleport(spawn, Instant::now()) {
            return false;
        }
        seat.spawned = true;
        seat.standing.respawn();
        let first = spawn.with_model(seat.model);
        if let Some(player) = self.players.get_mut(&id) {
            player.motion = Some(Motion {
                sequence: 0,
                transform: Some(first),
            });
        }
        true
    }

    /// Free `id`'s seat: the seat, its routing bucket and its place on the roster.
    fn remove(&mut self, id: PlayerId) {
        self.seats.remove(&id);
        self.entities.routing.forget(id);
        if self.players.remove(&id).is_some() {
            self.revision += 1;
        }
    }

    /// Free every seat whose connection ended at least [`GRACE`] before `now`.
    fn expire(&mut self, now: Instant) {
        let over: Vec<PlayerId> = self
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.left
                    .is_some_and(|left| now.saturating_duration_since(left) >= GRACE)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in over {
            info!(
                "player",
                "{} (player {}) did not come back: the seat is free",
                self.name(id),
                id.get()
            );
            self.remove(id);
        }
    }

    /// The roster side of a `RESUME`: the player's old motion no longer counts, and who holds
    /// the seat changed.
    fn retake(&mut self, handover: &Handover) {
        if let Some(player) = self.players.get_mut(&handover.id) {
            player.motion = None;
        }
        self.revision += 1;
        info!(
            "player",
            "player {} ({}) is back, on connection {}",
            handover.id.get(),
            self.name(handover.id),
            handover.to
        );
    }

    /// The player's name, for the log.
    fn name(&self, id: PlayerId) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {}", id.get()), |p| p.name.clone())
    }
}

/// A key as a frame spells it: `-` stands for the empty key.
fn unspelled(field: &str) -> &str {
    match field {
        "-" => "",
        key => key,
    }
}

/// The token a `RESUME <version> <token>` frame carries, once the frame is well formed.
fn resume_token(frame: &str) -> Result<&str, Error> {
    let words: Vec<&str> = frame.split_whitespace().collect();
    match words.as_slice() {
        ["RESUME", ours, given] if *ours == VERSION => token::validate(given).map(|()| *given),
        ["RESUME", ours, ..] if *ours == VERSION => Err(Error::BadFrame),
        ["RESUME", ..] => Err(Error::Version),
        _ => Err(Error::BadFrame),
    }
}

/// The seat whose token is `presented`. Every seat's token is compared, each in constant time,
/// and nothing stops at a match: the time taken tells nobody which seat it was, or whether any.
fn seat_by_token(lobby: &Lobby, presented: &str) -> Option<PlayerId> {
    lobby.seats.iter().fold(None, |hit, (id, seat)| {
        let same = key_matches(&seat.token, presented);
        hit.or(same.then_some(*id))
    })
}

/// Whether `supplied` is `expected`, byte for byte. For equal lengths the time taken does not
/// depend on where, or whether, they differ: every byte is looked at. (A length is no secret.)
fn key_matches(expected: &str, supplied: &str) -> bool {
    let (expected, supplied) = (expected.as_bytes(), supplied.as_bytes());
    if expected.len() != supplied.len() {
        return false;
    }
    let differences = expected
        .iter()
        .zip(supplied)
        .fold(0u8, |seen, (a, b)| seen | (a ^ b));
    std::hint::black_box(differences) == 0
}

#[cfg(test)]
impl Lobby {
    /// Move every departure `by` into the past, so tests need not wait out the grace time.
    fn rewind_departures(&mut self, by: Duration) {
        for seat in self.seats.values_mut() {
            if let Some(earlier) = seat.left.and_then(|left| left.checked_sub(by)) {
                seat.left = Some(earlier);
            }
        }
    }
}

#[cfg(test)]
mod lobby_tests;
#[cfg(test)]
mod quic_tests;
#[cfg(test)]
mod stream_tests;

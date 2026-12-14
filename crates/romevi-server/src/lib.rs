//! ROME VI's dedicated multiplayer server: one free-roam world, its seats
//! and every rule the players' games follow.
//!
//! The client crate (`romevi-session`) only knows the wire format and
//! reports what its title observes; the decisions are made here (who may
//! join, which motion is accepted, who sees whom). It speaks only its own
//! protocol version (`romevi_session::VERSION`); every other one is refused.
//! It keeps every player's health (`fights`), sends each player the others
//! near them as binary deltas (`views`), and pushes what it sends a player on
//! its own (events, packets) over that player's push stream (`LISTEN`, `push`).
//! Nothing in the client may depend on this crate.

use std::{
    collections::BTreeMap,
    io,
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use romevi_session::{
    Duplex, Error, FREE_ROAM, FREE_ROAM_WITHIN, MAX_PLAYERS, MODE, Motion, PLAYER_CEILING,
    PLAYER_ROLE, Player, PlayerId, VERSION, Wire, parse_field, push, validate_key, validate_name,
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
mod fights;
mod launcher;
mod moderation;
mod npcs;
pub mod portal;
mod profiles;
mod props;
mod referee;
mod streets;
#[doc(hidden)]
pub mod surface;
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

/// Connections open at once: two a player (its session and its push stream) at the most players
/// the protocol carries, and room for those joining, inspecting or downloading.
const MAX_SOCKETS: usize = 2 * romevi_session::PLAYER_CEILING + 64;
const MIN_REQUEST_GAP: Duration = Duration::from_millis(25);
/// The largest sync a game sends: a full sample, its header and its reports.
const MAX_SYNC: usize = 64
    + romevi_session::state::MAX_ENTRY
    + romevi_session::state::MAX_REPORTS * romevi_session::state::MAX_REPORT_BYTES;
/// How often a push stream carries the world's clock (`romevi:world`).
const CLOCK_EVERY: Duration = Duration::from_secs(60);
/// How long a member's seat outlives its connection: a client whose TCP
/// connection dropped resumes with its token within this time. It is the game's own reconnect
/// window, so a game never gives up while its seat is still kept, nor finds it freed before
/// it gives up. (A seat whose launcher lease ended is freed at once all the same.)
const GRACE: Duration = romevi_session::RECONNECT_WINDOW;

pub struct ServerOptions {
    pub listen: SocketAddr,
    pub capacity: usize,
    /// The key players join with when the server has no player accounts
    /// (empty: an open loopback server). Account servers ignore it.
    pub key: String,
}

/// The server's own record of one seat, beside the `Player` every member sees.
struct Seat {
    datagram: Option<datagrams::Peer>,
    /// A resource spawned the player and their game confirmed it (`player:Spawn`).
    spawned: bool,
    launcher: Option<String>,
    /// The secret that resumes this seat.
    token: String,
    /// Which connection holds the seat. A resume takes a new number, so the
    /// old connection, if it is still open, can no longer act for it.
    connection: u64,
    /// When the connection dropped; the seat is freed after `GRACE`.
    left: Option<Instant>,
    /// The world epoch this member's title last reported in free roam.
    loaded: Option<u64>,
    /// Since when the server waits for this member's game to reach free roam
    /// (joining or taking the seat back); it is removed after `FREE_ROAM_WITHIN`.
    waiting: Instant,
    motion: MotionCheck,
    /// What this player's game was sent of the others, for deltas and interest. Its own lock,
    /// so a view is made after the world's is let go: taken alone or under the world's, never
    /// the other way round. A seat taken back gets a new one.
    viewer: Arc<Mutex<views::Viewer>>,
    /// The player's health as the server keeps it.
    standing: Standing,
    /// When the server last decoded a sync of this player's game.
    heard: Option<Instant>,
    /// The player profile (from their portal account) a sign-in ticket proved,
    /// when the member joined with one.
    profile: Option<u64>,
    /// That profile's portal account, which decides whether the player is an admin.
    account: Option<String>,
}

struct Lobby {
    players: BTreeMap<PlayerId, Player>,
    seats: BTreeMap<PlayerId, Seat>,
    next_id: u64,
    next_connection: u64,
    revision: u64,
    world_epoch: u64,
    /// The shared entities: vehicles, peds, objects.
    entities: entities::Registry,
}

pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

struct Shared {
    /// The name players see; the console may change it.
    public_name: std::sync::RwLock<Option<String>>,
    /// The server's id on the portal, from its license lease (`PUBLIC 1` names it).
    portal_id: std::sync::RwLock<Option<String>>,
    account_only: AtomicBool,
    datagram_port: std::sync::OnceLock<u16>,
    world: std::sync::OnceLock<world::Service>,
    require_launcher: AtomicBool,
    launchers: launcher::Registry,
    removals: moderation::Pending,
    /// Player slots now; the console may change them up to `slot_limit`.
    capacity: AtomicUsize,
    /// The most slots the license's plan allows.
    slot_limit: AtomicUsize,
    /// What the games' syncs have cost, for the console's `status`.
    load: Load,
    key: String,
    open_sockets: AtomicUsize,
    lobby: Mutex<Lobby>,
    /// Profiles and launcher sign-in (`db/profiles.redb`); none until it is set.
    accounts: std::sync::OnceLock<auth::Auth>,
    resources: std::sync::OnceLock<resources::Service>,
    voice: std::sync::OnceLock<Mutex<voice::Relay>>,
    /// Who may do what: ACEs and principals (server.cfg, the console, resources), and the
    /// server's owner, always an admin.
    permissions: romevi_script::ace::Aces,
    /// What the console shows and completes: resources and their commands.
    console: std::sync::RwLock<console::Catalog>,
    /// Variables resources read with `Server.GetSetting` (server.cfg `set`, the console's `set`).
    convars: romevi_script::Convars,
    /// The folder server.cfg is in: where the console's `exec` finds files.
    config_directory: std::sync::OnceLock<std::path::PathBuf>,
    /// The Discord presence resources set, by player, as the launcher reads it in the lease's
    /// answers (romevi-script `presence.rs`). The resource host keeps it current.
    presence: Mutex<BTreeMap<u64, serde_json::Value>>,
    /// Scripts' `GetPlayerProfile` calls, with the portal and waiting for the players
    /// (profiles.rs).
    profiles: profiles::Broker,
    /// The files of the running resources' pages (NUI), by hash: what `BLOB` serves.
    blobs: std::sync::RwLock<Arc<BTreeMap<String, Arc<Vec<u8>>>>>,
    /// What resources set for fights (`fights::Rules`).
    rules: Mutex<fights::Rules>,
    /// Explosions, projectiles and fire: the resources' rules, launches in flight, fires.
    blasts: Mutex<blasts::Book>,
    /// The relationship groups resources set between peds (`npcs::Relations`).
    relations: Mutex<npcs::Relations>,
    /// Models resources keep out of the shared streets (`SetStreetModelAllowed`), each with the
    /// resources that refused it.
    street_models: Mutex<BTreeMap<u64, std::collections::BTreeSet<String>>>,
    /// Each player's push stream: the connection it was opened on, and where its frames go.
    /// The server's own orders (the fight's) go here; the resources hold their own sender.
    streams: Mutex<BTreeMap<PlayerId, (u64, std::sync::mpsc::Sender<resources::Outgoing>)>>,
    started: Instant,
    address: SocketAddr,
}

impl Server {
    pub fn bind(options: ServerOptions) -> io::Result<Self> {
        Self::bind_access(options, false)
    }
    /// Account-backed access: players sign in with their portal account and
    /// need no shared key.
    pub fn bind_accounts(mut options: ServerOptions) -> io::Result<Self> {
        options.key.clear();
        Self::bind_access(options, true)
    }
    fn bind_access(options: ServerOptions, account_only: bool) -> io::Result<Self> {
        if !(2..=PLAYER_CEILING).contains(&options.capacity) {
            return Err(invalid("capacity must be between 2 and the player ceiling"));
        }
        validate_key(&options.key).map_err(|_| invalid("invalid server key"))?;
        if !account_only
            && !options.listen.ip().to_canonical().is_loopback()
            && options.key.is_empty()
        {
            return Err(invalid(
                "a server without accounts needs a key of 16 to 64 characters",
            ));
        }
        let listener = TcpListener::bind(options.listen)?;
        let shared = Shared {
            public_name: Default::default(),
            portal_id: Default::default(),
            account_only: AtomicBool::new(account_only),
            datagram_port: std::sync::OnceLock::new(),
            world: std::sync::OnceLock::new(),
            require_launcher: AtomicBool::new(account_only),
            launchers: launcher::Registry::default(),
            removals: moderation::Pending::default(),
            capacity: AtomicUsize::new(options.capacity),
            slot_limit: AtomicUsize::new(MAX_PLAYERS),
            load: Load::default(),
            key: options.key,
            open_sockets: AtomicUsize::new(0),
            accounts: std::sync::OnceLock::new(),
            resources: std::sync::OnceLock::new(),
            voice: std::sync::OnceLock::new(),
            permissions: Default::default(),
            console: Default::default(),
            convars: Default::default(),
            config_directory: std::sync::OnceLock::new(),
            presence: Default::default(),
            profiles: profiles::Broker::default(),
            blobs: Default::default(),
            rules: Mutex::new(fights::Rules::default()),
            blasts: Mutex::new(blasts::Book::default()),
            relations: Mutex::new(npcs::Relations::default()),
            street_models: Mutex::new(BTreeMap::new()),
            streams: Mutex::new(BTreeMap::new()),
            started: Instant::now(),
            address: listener.local_addr()?,
            lobby: Mutex::new(Lobby {
                players: BTreeMap::new(),
                seats: BTreeMap::new(),
                next_id: 1,
                next_connection: 1,
                revision: 0,
                world_epoch: 0,
                entities: entities::Registry::default(),
            }),
        };
        Ok(Self {
            listener,
            shared: Arc::new(shared),
        })
    }

    /// Keep profiles and answer the launcher's `AUTH` sign-in.
    pub fn set_accounts(&self, accounts: auth::Auth) {
        let _ = self.shared.accounts.set(accounts);
    }
    pub fn require_launcher(&self) {
        self.shared.require_launcher.store(true, Ordering::Release);
    }
    pub fn set_world(&self, path: &std::path::Path, weather: Option<u32>) -> anyhow::Result<()> {
        self.shared
            .world
            .set(world::Service::open(path, weather)?)
            .map_err(|_| anyhow::anyhow!("shared world already configured"))
    }
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub fn run(self) -> io::Result<()> {
        if self.shared.account_only.load(Ordering::Acquire) && self.shared.accounts.get().is_none()
        {
            return Err(invalid(
                "account access requires a configured accounts database",
            ));
        }
        for incoming in self.listener.incoming() {
            let socket = match incoming {
                Ok(socket) => socket,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            let old = self.shared.open_sockets.fetch_add(1, Ordering::Relaxed);
            let slot = SocketSlot(Arc::clone(&self.shared));
            if old >= MAX_SOCKETS {
                continue;
            }
            if let Err(error) = thread::Builder::new().name("romevi-session-peer".into()).spawn(move || {
                let result = slot.serve(socket);
                if let Err(error) = result
                    && !matches!(&error, Error::Io(io) if matches!(io.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::TimedOut | io::ErrorKind::ConnectionReset))
                {
                    debug!("player", "a connection ended: {error}");
                }
            }) {
                error!("server", "could not start a connection's worker: {error}");
            }
        }
        Ok(())
    }
}

struct SocketSlot(Arc<Shared>);

impl SocketSlot {
    fn serve(&self, socket: TcpStream) -> Result<(), Error> {
        self.0.serve(socket)
    }
}

impl Drop for SocketSlot {
    fn drop(&mut self) {
        self.0.open_sockets.fetch_sub(1, Ordering::Relaxed);
    }
}

struct Member<'a> {
    server: &'a Shared,
    id: PlayerId,
    connection: u64,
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

struct Requester {
    id: PlayerId,
    connection: u64,
}

impl Drop for Member<'_> {
    fn drop(&mut self) {
        let mut lobby = self.server.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.server.removals.forget(self.connection);
        if self.server.require_launcher.load(Ordering::Acquire)
            && lobby.seats.get(&self.id).is_some_and(|seat| {
                seat.connection == self.connection
                    && !seat
                        .launcher
                        .as_deref()
                        .is_some_and(|lease| self.server.launchers.valid(lease, seat.profile))
            })
        {
            let name = lobby.name(self.id);
            info!(
                "player",
                "{name} left · #{} · their launcher closed",
                self.id.get()
            );
            lobby.remove(self.id);
            return;
        }
        let Some(seat) = lobby.seats.get_mut(&self.id) else {
            return;
        };
        if seat.connection != self.connection {
            // Resumed on another connection, which now holds the seat.
            return;
        }
        // Keep the seat for `GRACE`.
        seat.left = Some(Instant::now());
        seat.connection = 0;
        debug!(
            "player",
            "{} lost the connection · #{} · their seat is kept {} s",
            lobby.name(self.id),
            self.id.get(),
            GRACE.as_secs()
        );
        if let Some(player) = lobby.players.get_mut(&self.id) {
            player.motion = None;
        }
        lobby.revision = lobby.revision.saturating_add(1);
    }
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
    fn requires_spawn(&self) -> bool {
        self.account_only.load(Ordering::Acquire) || self.resources.get().is_some()
    }
    fn expire_lobby(&self, lobby: &mut Lobby) {
        let now = Instant::now();
        lobby.expire(now);
        // A game still in its story after `FREE_ROAM_WITHIN` gives its slot back.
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
                "{} removed · their game did not reach free roam within {} minutes · #{}",
                lobby.name(id),
                FREE_ROAM_WITHIN.as_secs() / 60,
                id.get()
            );
            self.removals.remove(connection, moderation::Removal::Story);
            lobby.remove(id);
        }
        if self.require_launcher.load(Ordering::Acquire) {
            let revoked = lobby
                .seats
                .iter()
                .filter_map(|(id, seat)| {
                    (!seat
                        .launcher
                        .as_deref()
                        .is_some_and(|lease| self.launchers.valid(lease, seat.profile)))
                    .then_some(*id)
                })
                .collect::<Vec<_>>();
            for id in revoked {
                lobby.remove(id);
            }
        }
    }
    /// One TCP connection, from its first line to its end.
    fn serve(&self, socket: TcpStream) -> Result<(), Error> {
        let peer = socket.peer_addr()?.ip();
        self.serve_wire(Wire::new(socket)?, peer)
    }

    /// One byte stream from `peer`: its first line says what it is ([`Shared::serve_stream`]).
    fn serve_wire<S: Duplex>(&self, mut wire: Wire<S>, peer: IpAddr) -> Result<(), Error> {
        let hello = wire.read()?;
        self.serve_stream(wire, &hello, peer)
    }

    /// One stream from `peer` whose first line, `hello`, was read: a look at the server
    /// (`PUBLIC`, `INSPECT`), a launcher's sign-in (`AUTH`) or lease (`LAUNCHER`), a player's
    /// push stream (`LISTEN`) or voice (`VOICEJOIN`), or a game's session (`JOIN`, `RESUME`).
    /// The datagrams of a seat taken on it must come from `peer`.
    fn serve_stream<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        peer: IpAddr,
    ) -> Result<(), Error> {
        if hello == "PUBLIC 1" {
            return wire.write(&format!(
                "SERVER 1 {}",
                romevi_session::discovery::encode(&self.public_info()?)?
            ));
        }
        if hello.split_whitespace().next() == Some("LAUNCHER") {
            return self.serve_launcher(wire, hello);
        }
        if hello.split_whitespace().next() == Some("VOICEJOIN") {
            return self.serve_voice(wire, hello);
        }
        if hello.split_whitespace().next() == Some("LISTEN") {
            return self.serve_listen(wire, hello);
        }
        if hello.split_whitespace().next() == Some("INSPECT") {
            let response = authenticate(hello, &self.key)
                .and_then(|()| self.state(None))
                .unwrap_or_else(|error| format!("ERROR {}", error.code()));
            return wire.write(&response);
        }
        if hello.split_whitespace().next() == Some("AUTH") {
            let response = self.accounts.get().map_or_else(
                || "ERROR accounts-off".to_owned(),
                |accounts| accounts.answer(hello),
            );
            return wire.write(&response);
        }
        self.serve_session(wire, hello, peer)
    }

    /// A game's session: `JOIN` or `RESUME` takes a seat, then its requests until it ends.
    fn serve_session<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        peer: IpAddr,
    ) -> Result<(), Error> {
        let joined = if hello.split_whitespace().next() == Some("RESUME") {
            self.resume(hello)
        } else {
            self.join(hello)
        };
        let (member, token) = match joined {
            Ok(joined) => joined,
            Err(error) => return wire.write(&format!("ERROR {}", error.code())),
        };
        if let Some(seat) = self
            .lobby
            .lock()
            .map_err(|_| Error::BadFrame)?
            .seats
            .get_mut(&member.id)
            .filter(|seat| seat.connection == member.connection)
        {
            seat.datagram = Some(datagrams::Peer::new(peer));
        }
        wire.write(&format!("JOINED {} {token}", member.id))?;
        let mut last_request = Instant::now();
        loop {
            let frame = wire.read()?;
            if let Some(error) = self.removals.take(member.connection) {
                wire.write(&format!("ERROR {}", error.code()))?;
                return Ok(());
            }
            if let Some(wait) = MIN_REQUEST_GAP.checked_sub(last_request.elapsed()) {
                thread::sleep(wait);
            }
            last_request = Instant::now();
            if self.require_launcher.load(Ordering::Acquire) {
                let lobby = self.lobby.lock().map_err(|_| Error::Launcher)?;
                if !lobby.seats.get(&member.id).is_some_and(|seat| {
                    seat.launcher
                        .as_deref()
                        .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
                }) {
                    wire.write("ERROR launcher")?;
                    return Ok(());
                }
            }
            if !self.holds_seat(&member) {
                // The member resumed on another connection, which now acts
                // for the seat; this one stops answering.
                return Ok(());
            }
            // The frames that carry raw bytes: a page's files and packets.
            match frame.split_whitespace().next() {
                Some("BLOB") => {
                    match self.blob(&frame) {
                        Ok(chunk) => {
                            wire.write_with_bytes(&format!("DATA {}", chunk.len()), &chunk)?
                        }
                        Err(error) => wire.write(&format!("ERROR {}", error.code()))?,
                    }
                    continue;
                }
                Some("SYNC") => {
                    let mut fields = frame.split_whitespace().skip(1);
                    let length: usize = romevi_session::parse_field(fields.next())?;
                    // Bytes that are not frames would be left on the connection: it ends here.
                    if fields.next().is_some() || length == 0 || length > MAX_SYNC {
                        wire.write("ERROR bad-frame")?;
                        return Ok(());
                    }
                    let bytes = wire.read_bytes(length)?;
                    match self.sync(
                        &Requester {
                            id: member.id,
                            connection: member.connection,
                        },
                        &bytes,
                    ) {
                        Ok(view) => {
                            wire.write_with_bytes(&format!("VIEW {}", view.len()), &view)?
                        }
                        Err(error) => wire.write(&format!("ERROR {}", error.code()))?,
                    }
                    continue;
                }
                Some("PUSH") => {
                    let mut fields = frame.split_whitespace().skip(1);
                    let length: usize = romevi_session::parse_field(fields.next())?;
                    // An oversized or malformed PUSH leaves bytes that are not frames on the
                    // connection: it ends here.
                    if fields.next().is_some()
                        || length == 0
                        || length > romevi_session::packet::MAX_PACKET
                    {
                        wire.write("ERROR bad-frame")?;
                        return Ok(());
                    }
                    let packet = wire.read_bytes(length)?;
                    // Fights, vehicles, explosions, projectiles and fire are the server's own
                    // packets; the rest are the resources'.
                    let requester = Requester {
                        id: member.id,
                        connection: member.connection,
                    };
                    if let Some(answered) = self.own_packet(&requester, &packet) {
                        match answered {
                            Ok(()) => wire.write("OK")?,
                            Err(error) => wire.write(&format!("ERROR {}", error.code()))?,
                        }
                        continue;
                    }
                    let pushed = match self.resources.get() {
                        Some(service) => service.push(member.id, member.connection, packet),
                        None => Err(Error::Resource),
                    };
                    match pushed {
                        Ok(()) => wire.write("OK")?,
                        Err(error) => wire.write(&format!("ERROR {}", error.code()))?,
                    }
                    continue;
                }
                _ => {}
            }
            match self.request(&member, &frame) {
                Ok(response) => wire.write(&response)?,
                Err(error) => wire.write(&format!("ERROR {}", error.code()))?,
            }
        }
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

    /// `LISTEN <version> <token>`: a player's push stream. Everything the server sends this
    /// player on its own goes here as soon as it is ready: the resources' events and packets
    /// (through `resources::Service::listen`), and the world's clock when the stream opens and
    /// every [`CLOCK_EVERY`]; `PING` after [`push::PING_EVERY`] without anything else. The
    /// stream ends when its seat is freed or taken back on another connection.
    fn serve_listen<S: Duplex>(&self, mut wire: Wire<S>, hello: &str) -> Result<(), Error> {
        let mut fields = hello.split_whitespace().skip(1);
        if fields.next() != Some(VERSION) {
            return wire.write("ERROR version");
        }
        let supplied = fields.next().unwrap_or_default();
        if token::validate(supplied).is_err() || fields.next().is_some() {
            return wire.write("ERROR bad-frame");
        }
        // Every seat is compared, so the time taken does not say which matched.
        let found = {
            let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
            lobby.seats.iter().fold(None, |found, (id, seat)| {
                let matches = key_matches(&seat.token, supplied);
                if matches && seat.connection != 0 && seat.left.is_none() {
                    Some((*id, seat.connection))
                } else {
                    found
                }
            })
        };
        let Some((id, connection)) = found else {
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
            // The owner's settings and the player's bucket are read again at least every ping:
            // a change reaches every game within one, and a bucket's at once (`World`).
            let settings = self.world_settings();
            let (place, stamp) = self.place_of(id);
            if again
                || clock.is_none_or(|at| at.elapsed() >= CLOCK_EVERY)
                || sent != Some((settings, stamp))
            {
                if let Some(world) = self.world.get() {
                    let event = world.event_in(settings, &place)?;
                    wire.write(&format!("EVENTS {}", event.token()?))?;
                }
                clock = Some(Instant::now());
                sent = Some((settings, stamp));
                again = false;
            }
            let next = pushed.recv_timeout(push::PING_EVERY);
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
                    wire.write("PING")?;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        }
    }

    /// What the owner set for every game (population, telemetry), from the convars.
    pub(crate) fn world_settings(&self) -> world::Settings {
        self.convars
            .read()
            .map(|convars| world::Settings::from_convars(&convars))
            .unwrap_or_else(|_| world::Settings::from_convars(&Default::default()))
    }

    /// `BLOB <hash> <offset>`: a piece of a running resource's page.
    fn blob(&self, frame: &str) -> Result<Vec<u8>, Error> {
        let mut fields = frame.split_whitespace().skip(1);
        let hash = fields.next().ok_or(Error::BadFrame)?;
        let offset: usize = romevi_session::parse_field(fields.next())?;
        romevi_session::resource::validate_hash(hash)?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let blobs = Arc::clone(&*self.blobs.read().map_err(|_| Error::Resource)?);
        let bytes = blobs.get(hash).ok_or(Error::Resource)?;
        if offset > bytes.len() {
            return Err(Error::BadFrame);
        }
        let end = bytes
            .len()
            .min(offset + romevi_session::resource::ui::BLOB_CHUNK);
        Ok(bytes[offset..end].to_vec())
    }

    /// What a sign-in ticket proves: the profile id and its name. No ticket,
    /// or a server without player profiles, proves nothing; a ticket that
    /// does not check out is refused.
    fn signed_in(&self, ticket: Option<&str>) -> Result<Option<(u64, String, String)>, Error> {
        let (Some(ticket), Some(accounts)) = (ticket, self.accounts.get()) else {
            return Ok(None);
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let store = accounts.store();
        let id = store
            .ticket_key()
            .map_err(|_| Error::Ticket)?
            .check(ticket, now)
            .map_err(|_| Error::Ticket)?;
        let profile = store
            .profile(id)
            .map_err(|_| Error::Ticket)?
            .ok_or(Error::Ticket)?;
        if store.is_banned(id).map_err(|_| Error::Ticket)? {
            return Err(Error::Banned);
        }
        Ok(Some((id, profile.name, profile.account)))
    }

    /// `JOIN <version> guest <name> <key> [ticket] [lease]`. Every other
    /// version is refused with `ERROR version`. With a ticket from the
    /// launcher's sign-in, the profile's name is shown instead of `name`.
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
        validate_name(name)?;
        let supplied_key = fields.next().ok_or(Error::BadFrame)?;
        let optional = fields.next();
        let (ticket, launcher) = match optional {
            Some(value) if value.starts_with("l1.") => (None, Some(value)),
            ticket => (ticket, fields.next()),
        };
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let supplied_key = if supplied_key == "-" {
            ""
        } else {
            supplied_key
        };
        if !self.account_only.load(Ordering::Acquire) && !key_matches(&self.key, supplied_key) {
            return Err(Error::Key);
        }
        let signed = self.signed_in(ticket)?;
        let profile = signed.as_ref().map(|(id, _, _)| *id);
        self.authorize_profile(profile)?;
        if self.require_launcher.load(Ordering::Acquire)
            && !launcher.is_some_and(|lease| self.launchers.valid(lease, profile))
        {
            return Err(Error::Launcher);
        }
        let name = match &signed {
            Some((_, profile_name, _)) if validate_name(profile_name).is_ok() => {
                profile_name.as_str()
            }
            _ => name,
        };
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        if profile.is_some() && lobby.seats.values().any(|seat| seat.profile == profile) {
            return Err(Error::Ticket);
        }
        if lobby.players.len() >= self.capacity.load(Ordering::Acquire) {
            return Err(Error::Full);
        }
        // Player ids stay below the entities' (`romevi_session::entity::ENTITY_BASE`).
        if lobby.next_id >= u64::from(romevi_session::entity::ENTITY_BASE) {
            return Err(Error::Full);
        }
        let id = PlayerId::new(lobby.next_id);
        if let Some(lease) = launcher {
            self.launchers.bind(lease, id)?;
        }
        lobby.next_id = lobby.next_id.checked_add(1).ok_or(Error::Full)?;
        let previous = lobby.players.insert(
            id,
            Player {
                id,
                name: name.into(),
                motion: None,
            },
        );
        debug_assert!(previous.is_none());
        let token = token::issue();
        let connection = lobby.connect();
        lobby.seats.insert(
            id,
            Seat {
                datagram: None,
                spawned: false,
                launcher: launcher.map(str::to_owned),
                token: token.clone(),
                connection,
                left: None,
                loaded: None,
                waiting: Instant::now(),
                motion: MotionCheck::default(),
                viewer: Arc::default(),
                standing: Standing::default(),
                heard: None,
                profile,
                account: signed.as_ref().map(|(_, _, account)| account.clone()),
            },
        );
        lobby.revision = lobby.revision.saturating_add(1);
        let account = signed
            .as_ref()
            .map(|(_, _, account)| format!(" · account {account}"))
            .unwrap_or_default();
        info!(
            "player",
            "{name} joined · #{} · {}/{} players{account}",
            id.get(),
            lobby.players.len(),
            self.capacity.load(Ordering::Acquire)
        );
        Ok((
            Member {
                server: self,
                id,
                connection,
            },
            token,
        ))
    }

    /// `RESUME 5 <token>`: give a member its seat back on a new
    /// connection, within `GRACE` of losing the old one (or while the old
    /// one is still open but no longer answering). The player id is kept; the
    /// token is replaced, and the player enters the world again.
    fn resume(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let mut fields = frame.split_whitespace();
        if fields.next() != Some("RESUME") {
            return Err(Error::BadFrame);
        }
        if fields.next() != Some(VERSION) {
            return Err(Error::Version);
        }
        let supplied = fields.next().ok_or(Error::BadFrame)?;
        token::validate(supplied)?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        // Every seat is compared, so the time taken does not say which matched.
        let id = lobby
            .seats
            .iter()
            .fold(None, |found, (id, seat)| {
                let matches = key_matches(&seat.token, supplied);
                if matches { Some(*id) } else { found }
            })
            .ok_or(Error::Key)?;
        if self.require_launcher.load(Ordering::Acquire)
            && !lobby.seats.get(&id).is_some_and(|seat| {
                seat.launcher
                    .as_deref()
                    .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
            })
        {
            return Err(Error::Launcher);
        }
        let connection = lobby.connect();
        let token = token::issue();
        let seat = lobby.seats.get_mut(&id).ok_or(Error::Key)?;
        seat.token = token.clone();
        seat.connection = connection;
        seat.left = None;
        seat.spawned = false;
        seat.loaded = None;
        seat.waiting = Instant::now();
        seat.motion.restart();
        // A new viewer: a view of the old connection still being made goes to the old one.
        seat.viewer = Arc::default();
        seat.heard = None;
        if let Some(player) = lobby.players.get_mut(&id) {
            player.motion = None;
        }
        lobby.revision = lobby.revision.saturating_add(1);
        let name = lobby
            .players
            .get(&id)
            .map_or_else(String::new, |p| p.name.clone());
        info!("player", "{name} reconnected · #{}", id.get());
        Ok((
            Member {
                server: self,
                id,
                connection,
            },
            token,
        ))
    }

    fn holds_seat(&self, member: &Member<'_>) -> bool {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection)
    }

    fn request(&self, member: &Member<'_>, frame: &str) -> Result<String, Error> {
        self.request_for(
            &Requester {
                id: member.id,
                connection: member.connection,
            },
            frame,
        )
    }
    fn request_for(&self, member: &Requester, frame: &str) -> Result<String, Error> {
        if !self
            .lobby
            .lock()
            .map_err(|_| Error::Key)?
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection && seat.left.is_none())
        {
            return Err(Error::Key);
        }
        if self.require_launcher.load(Ordering::Acquire) {
            let lobby = self.lobby.lock().map_err(|_| Error::Launcher)?;
            let valid = lobby.seats.get(&member.id).is_some_and(|seat| {
                seat.launcher
                    .as_deref()
                    .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
            });
            if !valid {
                return Err(Error::Launcher);
            }
        }
        if matches!(
            frame.split_whitespace().next(),
            Some("RESOURCES" | "EVENT" | "UI")
        ) {
            return match self.resources.get() {
                Some(service) => service.frame(member.id, member.connection, frame),
                None if frame == "RESOURCES" => Ok("RESOURCES 0".into()),
                None => Err(Error::Resource),
            };
        }
        self.expire_lobby(&mut self.lobby.lock().unwrap_or_else(|e| e.into_inner()));
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("DATAGRAM") if fields.next().is_none() => self
                .datagram_port
                .get()
                .map(|port| format!("DATAGRAM {} {port}", romevi_session::datagram::FORMAT))
                .ok_or(Error::Resource),
            Some("POLL") if fields.next().is_none() => self.state(Some(member.id)),
            // Nothing to do: the game says it is there while its players' state goes over UDP
            // and nothing else uses this connection (a connection quiet for a frame's time ends).
            Some("KEEPALIVE") if fields.next().is_none() => Ok("OK".into()),
            Some("LOADED") => {
                let epoch: u64 = parse_field(fields.next())?;
                // Only a game that ended its own story enters the world: every
                // player is in free roam (see `romevi_session::FREE_ROAM`).
                if fields.next() != Some(FREE_ROAM) {
                    debug!(
                        "player",
                        "{} reported a world without free roam; refused",
                        member.id.get()
                    );
                    return Err(Error::Story);
                }
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                // A report for an older world arrives after a reset and
                // changes nothing; the client reports the new one next.
                if epoch == lobby.world_epoch
                    && let Some(seat) = lobby.seats.get_mut(&member.id)
                {
                    if seat.loaded.is_none() {
                        info!(
                            "player",
                            "{} is in free roam · #{}",
                            lobby.name(member.id),
                            member.id.get()
                        );
                    }
                    if let Some(seat) = lobby.seats.get_mut(&member.id) {
                        seat.loaded = Some(epoch);
                    }
                }
                Ok("OK".into())
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// The lobby as `viewer` is sent it, or all of it for inspection.
    fn state(&self, viewer: Option<PlayerId>) -> Result<String, Error> {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.encode_state(&lobby, viewer)
    }

    /// The roster: every player by id and name. Their state travels in views (`sync`).
    fn encode_state(&self, lobby: &Lobby, _viewer: Option<PlayerId>) -> Result<String, Error> {
        use std::fmt::Write as _;
        let mut frame = format!(
            "STATE {MODE} {} {} {}",
            lobby.revision,
            lobby.world_epoch,
            self.capacity.load(Ordering::Acquire)
        );
        for player in lobby.players.values() {
            write!(frame, " {}:{PLAYER_ROLE}:{}", player.id, player.name)
                .map_err(|_| Error::BadFrame)?;
        }
        Ok(frame)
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

    fn answer_sync(&self, member: &Requester, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        if self.require_launcher.load(Ordering::Acquire) {
            let lobby = self.lobby.lock().map_err(|_| Error::Launcher)?;
            let valid = lobby.seats.get(&member.id).is_some_and(|seat| {
                seat.launcher
                    .as_deref()
                    .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
            });
            if !valid {
                return Err(Error::Launcher);
            }
        }
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        self.expire_lobby(&mut lobby);
        let world = lobby.world_epoch;
        let requires_spawn = self.requires_spawn();
        let seat = lobby
            .seats
            .get_mut(&member.id)
            .filter(|seat| seat.connection == member.connection && seat.left.is_none())
            .ok_or(Error::Key)?;
        let sync = seat
            .viewer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .read(bytes)?;
        seat.heard = Some(now);
        let entered = seat.loaded == Some(world) && (!requires_spawn || seat.spawned);
        let transform = match sync.sample {
            Some(sample) => Some(validate::sanitize(sample.unpack()?)),
            None => None,
        };
        let motion = Motion {
            sequence: sync.sequence,
            transform,
        };
        let newer = lobby
            .players
            .get(&member.id)
            .ok_or(Error::BadFrame)?
            .motion
            .is_none_or(|old| motion.is_newer_than(old));
        let accepted = newer
            && sync.epoch == world
            && entered
            && lobby
                .seats
                .get_mut(&member.id)
                .is_some_and(|seat| seat.motion.accept(motion.transform, now));
        let clock = self.clock();
        let mut died = None;
        let mut happenings = Vec::new();
        if accepted {
            let player = lobby.players.get_mut(&member.id).ok_or(Error::BadFrame)?;
            player.motion = Some(motion);
            if let Some(pose) = motion.transform
                && let Some(seat) = lobby.seats.get_mut(&member.id)
            {
                died = seat.standing.observe(pose, now, clock);
            }
            // A seated player whose game shows them out of every vehicle leaves theirs.
            let in_vehicle = motion.transform.is_some_and(|pose| {
                pose.ride().is_some() || pose.action().has(romevi_session::action::IN_VEHICLE)
            });
            if let Some((entity, seat)) = lobby.entities.observe(member.id, in_vehicle, now) {
                happenings.push(entities::Happening::Left {
                    player: member.id,
                    entity,
                    seat,
                });
            }
        }
        // The entities its game simulates, from a game in the world. A vehicle its report shows
        // wrecked, or a ped dead, for the first time: resources hear it.
        if entered && sync.epoch == world {
            for report in &sync.reports {
                let was = lobby.entities.destroyed(report.id);
                if !lobby.entities.report(member.id, sync.sequence, report) {
                    continue;
                }
                lobby.entities.remember(report.id, clock);
                if was || !lobby.entities.destroyed(report.id) {
                    continue;
                }
                match lobby.entities.get(report.id) {
                    Some(entity) if entity.kind == romevi_session::entity::Kind::Ped => {
                        let (killer, weapon) = npcs::credited(&entity.life, now);
                        happenings.push(entities::Happening::Died {
                            entity: report.id,
                            killer,
                            weapon,
                        });
                    }
                    _ => happenings.push(entities::Happening::Destroyed { entity: report.id }),
                }
            }
        }
        happenings.extend(self.maintain_entities(&mut lobby, now));
        // Others are shown only to a game in the world, from where it is.
        let at = lobby
            .pose(member.id)
            .filter(|_| entered && sync.epoch == world);
        // Only the players of its routing bucket (`buckets`).
        let bucket = lobby.entities.routing.bucket_of(member.id);
        let others: Vec<(PlayerId, Option<romevi_session::Transform>)> = lobby
            .players
            .values()
            .filter(|player| player.id != member.id)
            .filter(|player| lobby.entities.routing.bucket_of(player.id) == bucket)
            .map(|player| {
                // Health as the server keeps it.
                let standing = lobby.seats.get(&player.id).map(|seat| &seat.standing);
                let pose = player
                    .motion
                    .and_then(|motion| motion.transform)
                    .map(|pose| standing.map_or(pose, |standing| standing.apply(pose)));
                (player.id, pose)
            })
            .collect();
        let header = views::Header {
            time: clock,
            revision: lobby.revision,
            epoch: world,
        };
        // What the view may carry is taken now; the view itself is made after the world's lock
        // is let go, under the viewer's own.
        let candidates = views::candidates(member.id, at, &lobby.entities);
        let viewer = Arc::clone(&lobby.seats.get(&member.id).ok_or(Error::Key)?.viewer);
        drop(lobby);
        self.load.held(now);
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
        // The player's own world killed them: the others' games and the resources are told.
        if let Some(death) = died {
            self.reported_death(member.id, death);
        }
        // Fire near them, and their burn.
        self.exposure(member.id);
        Ok(view)
    }
}

impl Lobby {
    fn connect(&mut self) -> u64 {
        let connection = self.next_connection;
        self.next_connection = self.next_connection.wrapping_add(1).max(1);
        connection
    }

    fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform> {
        self.players
            .get(&id)
            .and_then(|player| player.motion)
            .and_then(|motion| motion.transform)
    }

    /// Free a seat.
    fn remove(&mut self, id: PlayerId) {
        self.seats.remove(&id);
        self.entities.routing.forget(id);
        if self.players.remove(&id).is_none() {
            return;
        }
        self.revision = self.revision.saturating_add(1);
    }

    /// Free the seats whose connection dropped more than `GRACE` ago.
    fn expire(&mut self, now: Instant) {
        let expired: Vec<PlayerId> = self
            .seats
            .iter()
            .filter(|(_, seat)| {
                seat.left
                    .is_some_and(|left| now.saturating_duration_since(left) >= GRACE)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            info!("player", "{} left · #{}", self.name(id), id.get());
            self.remove(id);
        }
    }

    /// The player's name, for the log.
    fn name(&self, id: PlayerId) -> String {
        self.players
            .get(&id)
            .map_or_else(|| format!("player {}", id.get()), |p| p.name.clone())
    }
}

/// Check a one-shot `INSPECT <version> <key>` request. Inspection reads the
/// roster with the join key and never occupies a seat.
fn authenticate(frame: &str, expected_key: &str) -> Result<(), Error> {
    let mut fields = frame.split_whitespace();
    if fields.next() != Some("INSPECT") {
        return Err(Error::BadFrame);
    }
    if fields.next() != Some(VERSION) {
        return Err(Error::Version);
    }
    let supplied_key = fields.next().ok_or(Error::BadFrame)?;
    if fields.next().is_some() {
        return Err(Error::BadFrame);
    }
    let supplied_key = if supplied_key == "-" {
        ""
    } else {
        supplied_key
    };
    if !key_matches(expected_key, supplied_key) {
        return Err(Error::Key);
    }
    Ok(())
}

fn key_matches(expected: &str, supplied: &str) -> bool {
    expected.len() == supplied.len()
        && expected
            .bytes()
            .zip(supplied.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            == 0
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
impl Lobby {
    /// Move every dropped connection's departure into the past instead of
    /// sleeping through the grace time.
    fn rewind_departures(&mut self, by: Duration) {
        for seat in self.seats.values_mut() {
            if let Some(left) = seat.left.as_mut()
                && let Some(earlier) = left.checked_sub(by)
            {
                *left = earlier;
            }
        }
    }
}

#[cfg(test)]
mod lobby_tests;
#[cfg(test)]
mod stream_tests;

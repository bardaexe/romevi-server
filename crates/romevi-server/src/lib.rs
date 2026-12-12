//! ROME VI's dedicated multiplayer server: one free-roam world, its seats
//! and every rule the players' games follow.
//!
//! The client crate (`romevi-session`) only knows the wire format and
//! reports what its title observes; the decisions are made here (who may
//! join, which motion is accepted, who sees whom). It speaks only its own
//! protocol version (`romevi_session::VERSION`); every other one is refused.
//! It decides which of the people who fight a player in that player's world
//! (`NEARBY`) other players see, keeps every player's health and wanted
//! level, judges the hits the games report (`HITS`) and decides whose game
//! runs the police where players are together (`fights`).
//! Nothing in the client may depend on this crate.

use std::{
    collections::BTreeMap,
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use romevi_session::{
    Error, FREE_ROAM, FREE_ROAM_WITHIN, Hit, Hostile, MAX_HITS, MAX_HOSTILES, MAX_HOSTILES_SHOWN,
    MAX_PLAYERS, MODE, Motion, PLAYER_ROLE, Player, PlayerId, Seen, VERSION, Wire, Wound,
    parse_field, validate_key, validate_name, write_police_by,
};

#[macro_use]
pub mod log;
pub mod console;
mod resources;
pub use resources::Assets;
pub mod config;
mod datagrams;
pub mod discovery;
mod fights;
mod launcher;
mod moderation;
pub mod portal;
mod updates;
mod voice;
mod world;
use fights::{Standing, Wanted};
pub mod accounts;
pub mod auth;
pub mod names;
pub mod ticket;
mod token;
mod validate;
use validate::MotionCheck;

const MAX_SOCKETS: usize = 64;
const MIN_REQUEST_GAP: Duration = Duration::from_millis(25);
/// How long a member's seat outlives its connection: a client whose TCP
/// connection dropped resumes with its token within this time.
const GRACE: Duration = Duration::from_secs(20);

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
    /// A resource spawned the player and their game confirmed it (`SpawnPlayer`).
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
    /// The hostiles this member last reported near it (`NEARBY`), as the
    /// server accepted them, and when.
    nearby: Vec<Hostile>,
    nearby_at: Option<Instant>,
    /// The player's health and wanted level as the server keeps them.
    standing: Standing,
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
}

pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

struct Shared {
    downloads: std::sync::OnceLock<updates::Paths>,
    directory: std::sync::OnceLock<Mutex<discovery::Listings>>,
    /// The name players see; the console may change it.
    public_name: std::sync::RwLock<Option<String>>,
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
    key: String,
    open_sockets: AtomicUsize,
    lobby: Mutex<Lobby>,
    /// Profiles and launcher sign-in (`--accounts`); none without it.
    accounts: std::sync::OnceLock<auth::Auth>,
    resources: std::sync::OnceLock<resources::Service>,
    voice: std::sync::OnceLock<Mutex<voice::Relay>>,
    /// Who may do what: ACEs and principals (server.cfg, the console, resources), and the
    /// server's owner, always an admin.
    permissions: romevi_script::ace::Aces,
    /// What the console shows and completes: resources and their commands.
    console: std::sync::RwLock<console::Catalog>,
    /// Variables resources read with `GetConvar` (server.cfg `set`, the console's `set`).
    convars: romevi_script::Convars,
    /// The folder server.cfg is in: where the console's `exec` finds files.
    config_directory: std::sync::OnceLock<std::path::PathBuf>,
    /// The Discord presence resources set, by player, as the launcher reads it in the lease's
    /// answers (romevi-script `presence.rs`). The resource host keeps it current.
    presence: Mutex<BTreeMap<u64, serde_json::Value>>,
    /// The files of the running resources' pages (NUI), by hash: what `BLOB` serves.
    blobs: std::sync::RwLock<Arc<BTreeMap<String, Arc<Vec<u8>>>>>,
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
        if !(2..=MAX_PLAYERS).contains(&options.capacity) {
            return Err(invalid("capacity must be between 2 and 8"));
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
            downloads: std::sync::OnceLock::new(),
            directory: std::sync::OnceLock::new(),
            public_name: Default::default(),
            account_only: AtomicBool::new(account_only),
            datagram_port: std::sync::OnceLock::new(),
            world: std::sync::OnceLock::new(),
            require_launcher: AtomicBool::new(account_only),
            launchers: launcher::Registry::default(),
            removals: moderation::Pending::default(),
            capacity: AtomicUsize::new(options.capacity),
            slot_limit: AtomicUsize::new(MAX_PLAYERS),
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
            blobs: Default::default(),
            started: Instant::now(),
            address: listener.local_addr()?,
            lobby: Mutex::new(Lobby {
                players: BTreeMap::new(),
                seats: BTreeMap::new(),
                next_id: 1,
                next_connection: 1,
                revision: 0,
                world_epoch: 0,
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
    pub fn set_population(&self, path: &std::path::Path) -> anyhow::Result<()> {
        self.shared
            .world
            .get()
            .ok_or_else(|| anyhow::anyhow!("configure the world before population"))?
            .population(path)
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
            let players = self.server.world_players(&lobby);
            drop(lobby);
            if let Some(world) = self.server.world.get() {
                world.disconnect(self.id.get(), &players);
            }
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
        if let Some(seat) = lobby.seats.get_mut(&self.id) {
            seat.nearby.clear();
        }
        lobby.revision = lobby.revision.saturating_add(1);
        let players = self.server.world_players(&lobby);
        drop(lobby);
        if let Some(world) = self.server.world.get() {
            world.disconnect(self.id.get(), &players);
        }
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
    /// (`identifier.romevi:<profile>`, `identifier.account:<portal account>`).
    fn principals(&self, id: PlayerId, seat: &Seat) -> Vec<String> {
        let mut list = vec![format!("player.{}", id.get())];
        if let Some(profile) = seat.profile {
            list.push(format!("identifier.romevi:{profile}"));
        }
        if let Some(account) = &seat.account {
            list.push(format!("identifier.account:{account}"));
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
    fn world_players(&self, lobby: &Lobby) -> Vec<(u64, [f32; 3])> {
        lobby
            .players
            .values()
            .filter_map(|player| {
                let seat = lobby.seats.get(&player.id)?;
                if seat.left.is_some()
                    || seat.connection == 0
                    || seat.loaded != Some(lobby.world_epoch)
                    || (self.requires_spawn() && !seat.spawned)
                {
                    return None;
                }
                if self.require_launcher.load(Ordering::Acquire)
                    && !seat
                        .launcher
                        .as_deref()
                        .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
                {
                    return None;
                }
                Some((player.id.get(), player.motion?.transform?.position()))
            })
            .collect()
    }
    fn serve(&self, socket: TcpStream) -> Result<(), Error> {
        let peer_address = socket.peer_addr()?;
        let peer = peer_address.ip();
        let mut wire = Wire::new(socket)?;
        let hello = wire.read()?;
        if matches!(hello.split_whitespace().next(), Some("GET" | "HEAD")) {
            let mut socket = wire.into_inner();
            return match self.downloads.get() {
                Some(paths) => paths.answer(socket, &hello),
                None => updates::status(&mut socket, "404 Not Found"),
            }
            .map_err(Error::from);
        }
        if matches!(hello.split_whitespace().next(), Some("BROWSE" | "ANNOUNCE")) {
            if let Some(directory) = self.directory.get() {
                return discovery::answer_wire(wire, peer_address, &hello, directory, false);
            }
            return wire.write("ERROR discovery-off");
        }
        if hello == "PUBLIC 1" {
            return wire.write(&format!(
                "SERVER 1 {}",
                romevi_session::discovery::encode(&self.public_info()?)?
            ));
        }
        if hello.split_whitespace().next() == Some("LAUNCHER") {
            return self.serve_launcher(wire, &hello);
        }
        if hello.split_whitespace().next() == Some("VOICEJOIN") {
            return self.serve_voice(wire, &hello);
        }
        if hello.split_whitespace().next() == Some("INSPECT") {
            let response = authenticate(&hello, &self.key)
                .and_then(|()| self.state(None))
                .unwrap_or_else(|error| format!("ERROR {}", error.code()));
            return wire.write(&response);
        }
        if hello.split_whitespace().next() == Some("AUTH") {
            let response = self.accounts.get().map_or_else(
                || "ERROR accounts-off".to_owned(),
                |accounts| accounts.answer(&hello),
            );
            return wire.write(&response);
        }
        let joined = if hello.split_whitespace().next() == Some("RESUME") {
            self.resume(&hello)
        } else {
            self.join(&hello)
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
            // The frames that carry raw bytes (protocol 11): a page's files and packets.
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
                Some("PULL") => {
                    let packet = match (frame.as_str(), self.resources.get()) {
                        ("PULL", Some(service)) => service.pull(member.id, member.connection),
                        ("PULL", None) => Ok(Vec::new()),
                        _ => Err(Error::BadFrame),
                    };
                    match packet {
                        Ok(packet) => {
                            wire.write_with_bytes(&format!("DATA {}", packet.len()), &packet)?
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
                Ok(response) => {
                    let response = if response.starts_with("STATE ") {
                        match self.resources.get() {
                            Some(service) => service.append(member.id, response)?,
                            None => response,
                        }
                    } else {
                        response
                    };
                    wire.write(&response)?;
                }
                Err(error) => wire.write(&format!("ERROR {}", error.code()))?,
            }
        }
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
                nearby: Vec::new(),
                nearby_at: None,
                standing: Standing::default(),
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
            false,
        )
    }
    fn request_for(
        &self,
        member: &Requester,
        frame: &str,
        unreliable: bool,
    ) -> Result<String, Error> {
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
            Some("RESOURCES" | "FILES" | "FETCH" | "EVENT" | "UI")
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
                .map(|port| format!("DATAGRAM 1 {port}"))
                .ok_or(Error::Resource),
            Some("WORLD") => {
                let payload = fields.next().ok_or(Error::BadFrame)?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let players = {
                    let lobby = self.lobby.lock().map_err(|_| Error::BadFrame)?;
                    self.world_players(&lobby)
                };
                self.world.get().ok_or(Error::Resource)?.exchange(
                    member.id.get(),
                    payload,
                    &players,
                )
            }
            Some("POLL") if fields.next().is_none() => {
                if unreliable {
                    let lobby = self.lobby.lock().map_err(|_| Error::BadFrame)?;
                    self.encode_state(&lobby, Some(member.id), &[])
                } else {
                    self.state(Some(member.id))
                }
            }
            Some("SYNC") => {
                let epoch: u64 = parse_field(fields.next())?;
                let motion = Motion::parse(&mut fields)?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                // A ride or combat state the server does not believe is
                // dropped; the pose itself is checked below.
                let motion = Motion {
                    transform: motion.transform.map(validate::sanitize),
                    ..motion
                };
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                let world = lobby.world_epoch;
                let now = Instant::now();
                let newer = lobby
                    .players
                    .get(&member.id)
                    .ok_or(Error::BadFrame)?
                    .motion
                    .is_none_or(|old| motion.is_newer_than(old));
                let open = newer && epoch == world;
                // Only after this member reported the world loaded, and only
                // motion that passes the server's checks.
                let accepted = open
                    && lobby.seats.get_mut(&member.id).is_some_and(|seat| {
                        if seat.connection != member.connection
                            || seat.loaded != Some(world)
                            || (self.requires_spawn() && !seat.spawned)
                        {
                            return false;
                        }
                        seat.motion.accept(motion.transform, now)
                    });
                if accepted {
                    let player = lobby.players.get_mut(&member.id).ok_or(Error::BadFrame)?;
                    player.motion = Some(motion);
                    lobby.revision = lobby.revision.saturating_add(1);
                    if let Some(pose) = motion.transform {
                        lobby.observe(member.id, pose, now);
                    }
                }
                let wounds = if unreliable {
                    Vec::new()
                } else {
                    lobby.take_wounds(member.id)
                };
                self.encode_state(&lobby, Some(member.id), &wounds)
            }
            Some("HITS") => {
                let epoch: u64 = parse_field(fields.next())?;
                let count: usize = parse_field(fields.next())?;
                if count > MAX_HITS {
                    return Err(Error::BadFrame);
                }
                let hits = (0..count)
                    .map(|_| Hit::parse(fields.next().ok_or(Error::BadFrame)?))
                    .collect::<Result<Vec<_>, _>>()?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                let world = lobby.world_epoch;
                if epoch == world
                    && lobby.seats.get(&member.id).is_some_and(|seat| {
                        seat.loaded == Some(world) && (!self.requires_spawn() || seat.spawned)
                    })
                {
                    let now = Instant::now();
                    for hit in hits {
                        let target = match hit {
                            Hit::Player(id, _) | Hit::Local(id, _) => Some(id),
                            Hit::Hostile { .. } => None,
                        };
                        if self.requires_spawn()
                            && target.is_some_and(|id| {
                                !lobby.seats.get(&id).is_some_and(|seat| seat.spawned)
                            })
                        {
                            continue;
                        }
                        lobby.hit(member.id, hit, now);
                    }
                    lobby.revision = lobby.revision.saturating_add(1);
                }
                Ok("OK".into())
            }
            Some("NEARBY") => {
                let epoch: u64 = parse_field(fields.next())?;
                let count: usize = parse_field(fields.next())?;
                if count > MAX_HOSTILES {
                    return Err(Error::BadFrame);
                }
                let reported = (0..count)
                    .map(|_| Hostile::parse(fields.next().ok_or(Error::BadFrame)?))
                    .collect::<Result<Vec<_>, _>>()?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                let world = lobby.world_epoch;
                let reporter = lobby
                    .players
                    .get(&member.id)
                    .and_then(|player| player.motion)
                    .and_then(|motion| motion.transform);
                let seat = lobby.seats.get_mut(&member.id).ok_or(Error::BadFrame)?;
                // Only from a member in the current world with an accepted
                // pose, and only those the server believes (`validate`).
                if epoch == world && seat.loaded == Some(world) {
                    seat.nearby =
                        reporter.map_or_else(Vec::new, |pose| validate::nearby(pose, reported));
                    seat.nearby_at = Some(Instant::now());
                    lobby.revision = lobby.revision.saturating_add(1);
                }
                Ok("OK".into())
            }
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
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let wounds = viewer.map_or_else(Vec::new, |id| lobby.take_wounds(id));
        self.encode_state(&lobby, viewer, &wounds)
    }

    /// Inspection sees every player's motion. A member sees other players'
    /// motion only once it has loaded the current world, and only for
    /// players near its own pose (`validate`); the others are listed without
    /// motion.
    /// After the players, a member is sent whose game runs its police (when
    /// not its own) and `wounds`, the damage ordered on its hostiles.
    fn encode_state(
        &self,
        lobby: &Lobby,
        viewer: Option<PlayerId>,
        wounds: &[Wound],
    ) -> Result<String, Error> {
        use std::fmt::Write as _;
        let filter = viewer.map(|id| {
            let loaded =
                lobby.seats.get(&id).and_then(|seat| seat.loaded) == Some(lobby.world_epoch);
            let pose = lobby
                .players
                .get(&id)
                .and_then(|player| player.motion)
                .and_then(|motion| motion.transform)
                .filter(|_| loaded);
            (id, pose)
        });
        let mut frame = format!(
            "STATE {MODE} {} {} {}",
            lobby.revision,
            lobby.world_epoch,
            self.capacity.load(Ordering::Acquire)
        );
        for player in lobby.players.values() {
            write!(frame, " {}:{PLAYER_ROLE}:{}", player.id, player.name)
                .map_err(|_| Error::BadFrame)?;
            let visible = match filter {
                None => true,
                Some((id, _)) if id == player.id => true,
                Some((_, pose)) => pose.is_some_and(|viewer| {
                    player
                        .motion
                        .and_then(|motion| motion.transform)
                        .is_some_and(|other| validate::within_interest(viewer, other))
                }),
            };
            if let Some(motion) = player.motion.filter(|_| visible) {
                // Health and wanted level as the server keeps them.
                let standing = lobby.seats.get(&player.id).map(|seat| &seat.standing);
                let transform = motion
                    .transform
                    .map(|pose| standing.map_or(pose, |standing| standing.apply(pose)));
                Motion {
                    transform,
                    ..motion
                }
                .write(':', &mut frame)?;
            }
        }
        if let Some(owner) = viewer.and_then(|id| lobby.police_owner(id)) {
            write_police_by(owner, &mut frame)?;
        }
        for wound in wounds {
            wound.write(&mut frame)?;
        }
        for seen in self.hostiles_for(lobby, filter, Instant::now()) {
            seen.write(&mut frame)?;
        }
        if let Some(world) = self.world.get() {
            world.append(&mut frame)?;
        }
        Ok(frame)
    }

    /// The other players' hostiles a member is sent: those still fresh
    /// (`validate::NEARBY_FRESH`), within its interest, nearest first, at
    /// most `MAX_HOSTILES_SHOWN`. Inspection (`None`) sees the first of all.
    /// A member that has not loaded the world or has no pose sees none.
    fn hostiles_for(
        &self,
        lobby: &Lobby,
        filter: Option<(PlayerId, Option<romevi_session::Transform>)>,
        now: Instant,
    ) -> Vec<Seen> {
        let mut seen: Vec<(f32, Seen)> = Vec::new();
        for (owner, seat) in &lobby.seats {
            let fresh = seat
                .nearby_at
                .is_some_and(|at| now.saturating_duration_since(at) <= validate::NEARBY_FRESH);
            if !fresh || seat.left.is_some() {
                continue;
            }
            for hostile in &seat.nearby {
                let distance = match filter {
                    None => 0.0,
                    Some((viewer, _)) if viewer == *owner => continue,
                    Some((_, None)) => continue,
                    Some((_, Some(pose))) => {
                        let distance = validate::distance(pose, hostile.transform);
                        if distance > validate::INTEREST_RADIUS {
                            continue;
                        }
                        distance
                    }
                };
                seen.push((
                    distance,
                    Seen {
                        owner: *owner,
                        hostile: *hostile,
                    },
                ));
            }
        }
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        seen.into_iter()
            .take(MAX_HOSTILES_SHOWN)
            .map(|(_, seen)| seen)
            .collect()
    }
}

impl Lobby {
    fn take_wounds(&mut self, id: PlayerId) -> Vec<Wound> {
        self.seats
            .get_mut(&id)
            .map_or_else(Vec::new, |seat| std::mem::take(&mut seat.standing.wounds))
    }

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

    /// Every member with a pose, its wanted level as the server keeps it.
    fn wanted(&self) -> Vec<Wanted> {
        self.seats
            .iter()
            .filter(|(_, seat)| seat.left.is_none())
            .map(|(id, seat)| Wanted {
                id: *id,
                pose: self.pose(*id),
                wanted: seat.standing.wanted,
            })
            .collect()
    }

    /// Whose game runs the police around `id`, when not its own.
    fn police_owner(&self, id: PlayerId) -> Option<PlayerId> {
        let members = self.wanted();
        let viewer = members.iter().find(|member| member.id == id)?;
        fights::police_owner(*viewer, &members)
    }

    /// Take a member's accepted pose into its standing: its health, its
    /// wanted level and the crimes it did with others near it.
    fn observe(&mut self, id: PlayerId, pose: romevi_session::Transform, now: Instant) {
        let owner = self.police_owner(id);
        let members = self.wanted();
        // Those whose police this member's game runs, before its level changes.
        let following: Vec<PlayerId> = members
            .iter()
            .filter(|member| {
                member.id != id && fights::police_owner(**member, &members) == Some(id)
            })
            .map(|member| member.id)
            .collect();
        let Some(seat) = self.seats.get_mut(&id) else {
            return;
        };
        let rose = seat.standing.observe(pose, owner.is_some(), now);
        let wanted = seat.standing.wanted;
        if wanted == 0 {
            // The police lost this player: they lost those with it too.
            for other in &following {
                if let Some(seat) = self.seats.get_mut(other) {
                    seat.standing.clear_wanted();
                }
            }
        }
        if rose {
            // Crimes done together: those near who fought recently.
            for member in &members {
                let near = member
                    .pose
                    .is_some_and(|other| validate::distance(pose, other) <= fights::TOGETHER);
                if member.id != id
                    && near
                    && let Some(seat) = self.seats.get_mut(&member.id)
                    && seat.standing.fought_recently(now)
                {
                    seat.standing.raise(wanted, now);
                }
            }
        }
    }

    /// Judge one hit `shooter`'s game saw (`fights`).
    fn hit(&mut self, shooter: PlayerId, hit: Hit, now: Instant) {
        let Some(from) = self.pose(shooter) else {
            return;
        };
        if self.seats.get(&shooter).is_some_and(|seat| {
            seat.standing
                .apply(from)
                .combat()
                .is_some_and(|combat| combat.health == 0)
        }) {
            return;
        }
        let reaches = |pose: Option<romevi_session::Transform>| {
            pose.is_some_and(|pose| validate::distance(from, pose) <= fights::HIT_REACH)
        };
        if !self
            .seats
            .get_mut(&shooter)
            .is_some_and(|seat| seat.standing.may_hit(now))
        {
            return;
        }
        match hit {
            Hit::Player(target, amount)
                if target != shooter
                    && reaches(self.pose(target))
                    && self.seats.get(&target).is_some_and(|seat| {
                        seat.left.is_none()
                            && seat.connection != 0
                            && seat.loaded == Some(self.world_epoch)
                    }) =>
            {
                if let Some(seat) = self.seats.get_mut(&target) {
                    seat.standing.hurt(amount.min(romevi_session::MAX_HIT));
                }
            }
            Hit::Hostile { owner, id, amount } if owner != shooter => {
                let fresh = |seat: &Seat| {
                    seat.left.is_none()
                        && seat.nearby_at.is_some_and(|at| {
                            now.saturating_duration_since(at) <= validate::NEARBY_FRESH
                        })
                };
                let known = self
                    .seats
                    .get(&owner)
                    .filter(|seat| fresh(seat))
                    .is_some_and(|seat| {
                        seat.nearby
                            .iter()
                            .any(|hostile| hostile.id == id && reaches(Some(hostile.transform)))
                    });
                if !known {
                    return;
                }
                if let Some(seat) = self.seats.get_mut(&owner) {
                    seat.standing.wound(Wound {
                        id,
                        amount: amount.min(fights::HOSTILE_MOST),
                    });
                }
                if let Some(seat) = self.seats.get_mut(&shooter) {
                    seat.standing.fought(now);
                    seat.standing.raise(1, now);
                }
            }
            // Only the game that runs the police around the target may say
            // its world hurt the target.
            Hit::Local(target, amount)
                if target != shooter
                    && reaches(self.pose(target))
                    && self.police_owner(target) == Some(shooter) =>
            {
                if let Some(seat) = self.seats.get_mut(&target) {
                    seat.standing.hurt(amount.min(fights::LOCAL_MOST));
                }
            }
            _ => {}
        }
    }

    /// Free a seat.
    fn remove(&mut self, id: PlayerId) {
        self.seats.remove(&id);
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

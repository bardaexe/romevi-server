//! ROME VI's private session protocol. It has no access to the title's saves.
//!
//! This crate is the client side only: the message types, their wire format
//! (`Wire`, the `parse`/`write` functions, `parse_snapshot`), the client's
//! `Connection` and the title-side exchange in `game`. The client reports
//! what its title observes and applies what the server decides; it holds no
//! game rule of its own. The dedicated server and every rule it applies
//! live in `romevi-server`, which depends on this crate and is meant
//! to move to a private repository; nothing here depends on it. The format
//! functions are public so that the server can use them, and they apply no
//! rules beyond checking that a frame is well formed.

use std::{
    io::{self, BufRead, BufReader, Write},
    net::{SocketAddr, TcpStream},
    str::FromStr,
    time::{Duration, Instant},
};

pub mod blast;
pub mod bones;
pub mod resource;

mod inspect;
pub use inspect::inspect;

pub mod entity;
mod motion;
pub use motion::{Action, Combat, DRIVER, Gait, MAX_SEAT, Motion, Ride, Transform, action};
pub mod remote;
pub mod state;

pub const DEFAULT_ADDRESS: &str = "127.0.0.1:46060";
/// The session protocol. The client reports what its title observes and
/// applies what the server decides; it makes no game decision itself.
///
/// There is one mode, free roam: every player is an equal member of the
/// server's world. The words older protocols had for other modes stay on the
/// wire: `STATE` names the mode [`MODE`] and every player has the role
/// [`PLAYER_ROLE`].
///
/// - `JOIN 16 guest <name> <key>`, answered `JOINED <id> <token>`; `RESUME 16
///   <token>` takes the same seat back after a dropped connection.
/// - `POLL`, answered with `STATE`: the roster (who is on the server, by id and name).
/// - `KEEPALIVE`, answered `OK`, every 2 seconds: the server ends a connection quiet for 5, and
///   while `SYNC` goes over UDP nothing else may use this one that long.
/// - `SYNC <length>` and that many bytes ([`state::Sync`]: the game's own player's state and the
///   entities it simulates), answered `VIEW <length>` and its bytes ([`state::View`]: the
///   players and entities near it). Over UDP
///   ([`datagram`]) the same bytes travel without the frame.
/// - `LOADED <epoch> free-roam`: the title is in that world in free roam, its
///   own story ended (the client ends every game script but its own once the
///   player is in control). Until it says so, the server sends this client no
///   other player's motion, ignores its own and lets no resource spawn it; a
///   `LOADED` without `free-roam` is refused with `ERROR story`, and a player
///   who has not reached free roam within [`FREE_ROAM_WITHIN`] is removed with
///   the same error.
/// - `INSPECT 16 <key>`: read the roster without taking a seat.
/// - `RESOURCES`, answered `RESOURCES <count>` and `<name>:<version>` for each running
///   resource (its version is the hash of its page), and `EVENT romevi:spawned <args>`,
///   answered `OK`: the game is in the world after a spawn. A resource's scripts stay on the
///   server; what a game gets of a resource is its page.
/// - `UI <resource>`, answered `UI <size> <hash>`: the index of the resource's page
///   ([`resource::ui::UiIndex`]), or `UI 0 -` when it has none.
/// - `BLOB <hash> <offset>`, answered `DATA <length>` and then `length` raw bytes: a piece
///   (at most [`resource::ui::BLOB_CHUNK`]) of the index or of a page's file, named by its
///   BLAKE3 hash.
/// - `PUSH <length>` followed by packets ([`packet::ToServer`], one a line), answered `OK`.
///
/// What the server sends a player on its own comes over a second connection, the push stream
/// ([`Connection::listen`]): `LISTEN 16 <token>` with the seat's token, answered `LISTENING`,
/// and then, as soon as each is ready, `EVENTS <token>...` (resource events, oldest first, as
/// [`resource::Event::token`] writes them) and `DATA <length>` followed by packets
/// ([`packet::ToClient`], one a line, at most [`packet::MAX_PACKET`] bytes); `PING` when
/// nothing was sent for a while. A stream ends when its seat is taken back on another
/// connection. A server or client of another version answers `ERROR version`, and the client
/// never falls back.
///
/// Protocol 12 replaced polling with the push stream: `STATE` carries no events (`~`) or
/// packet count (`+`) and `PULL` is gone. It also removed `NEARBY`, `HITS`, `WORLD` and the
/// hostile, wound and police tokens of `STATE` (protocols 8 and 9).
///
/// Protocol 13 added in-game functions: the `fn.*` packets of [`packet`].
///
/// Protocol 14 sends players' state as packed binary with deltas ([`state`]): `SYNC` carries
/// bytes and is answered `VIEW`, the UDP lane carries the same bytes, and `STATE` is the roster
/// only. A player's state gained its model, its health's maximum and more action flags, and lost
/// the wanted level. `romevi:world` (schema 2) also carries the server's population and
/// telemetry settings. Fights: a game reports its shots (`fight.shot`), the server orders
/// damage and deaths (`romevi:damage`, `romevi:refused`).
///
/// Protocol 15 adds shared entities (vehicles, [`entity`]): a sync also carries the state of
/// the entities its game simulates, and a view the entities near the player, as deltas; a game
/// proposes its own vehicle for the shared world (`vehicle.propose`), asks for seats
/// (`vehicle.seat`) and says when its player left one (`vehicle.leave`); the server answers on
/// the push stream (`romevi:proposal`, `romevi:seat`) and orders seats (`romevi:seatOrder`).
/// It also adds explosions, projectiles and fire: a game claims them ([`blast`]:
/// `blast.explosion`, `blast.projectile`, `blast.fire`, and `blast.burning` while its player
/// burns), says whether its game hooks are on (`game.hooks`), and the server orders them
/// (`romevi:explosion`, `romevi:projectile`, `romevi:fire`, `romevi:blastRefused`).
/// Phase 4, still 15 (nothing of it had shipped): views carry peds and objects resources create
/// (with a detail part, which vehicles use for their seats), a game's reports their state, a
/// shot may name the shared ped that fired it (`shooter`), a game says when a ped's task ended
/// (`ped.task`) and claims pickups (`pickup.take`); the server answers `romevi:pickup` and pushes
/// `romevi:relationships`.
/// Phase 5, still 15 (nothing of it had shipped either): shared streets. The server gives each
/// game the cells it populates (`romevi:streets`); a game proposes the pedestrians and traffic
/// its own population made there (`street.propose`), answered `romevi:street`, and they are
/// entities like the others, marked in a view by the kind byte's high bit
/// ([`entity::STREET`]). A door's detail carries its hash in the door system. A roster or a
/// listing may name up to [`PLAYER_CEILING`] slots (the server's owner sets `max_players`,
/// [`MAX_PLAYERS`] by default).
/// Protocol 16 (the scripting API) removes client scripts: `FILES`, `FETCH` and `CHUNK` are
/// gone (a page comes by `UI`/`BLOB`), `EVENT` takes only `romevi:spawned`, the push stream
/// carries no resource events for games' scripts, and every in-game function runs with the
/// API's values (the task id's API bit is gone).
/// Protocols 12, 13, 14 and 15 never shipped: a game and a server talk only when both are 16.
pub const VERSION: &str = "16";
pub mod datagram;
pub mod discovery;
pub mod natives;
pub mod packet;
pub mod push;
pub use push::{Listener, Pushed};
pub mod shared_world;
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
/// that comes back within it takes the same seat back ([`Connection::resume`]).
pub const RECONNECT_WINDOW: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
/// How often a game whose connection is otherwise quiet says it is there
/// ([`Connection::keep_alive`]): well inside [`FRAME_TIMEOUT`].
pub const KEEPALIVE_EVERY: Duration = Duration::from_secs(2);

/// The only game mode: the word `STATE`, the server list and the portal use.
pub const MODE: &str = "free-roam";
/// The role word every player carries in `JOIN` and `STATE`. Protocol 10
/// keeps the field; there is no other role.
pub const PLAYER_ROLE: &str = "guest";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerId(u64);

impl PlayerId {
    /// Player IDs are issued by the server; clients only read them.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for PlayerId {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    /// The player's latest motion as the server keeps it. `STATE` never carries it: players'
    /// state travels in views ([`state::View`]), so a parsed roster has none.
    pub motion: Option<Motion>,
}

/// One view from the server, read: when it was made (the server's milliseconds), the roster's
/// revision, the world, every player in range with their state, and every shared entity the
/// game knows of now.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub time: u32,
    pub revision: u64,
    pub world_epoch: u64,
    pub players: Vec<(PlayerId, Option<Transform>)>,
    pub entities: Vec<entity::Shared>,
}

/// What the server has of the entities a game reported once it confirmed a sync: each one's
/// generation and body.
type Reported = std::collections::BTreeMap<entity::EntityId, (u32, entity::PackedBody)>;

/// What a connection keeps to send and read deltas: its own samples and reports by number, and
/// what it knew after each view it decoded.
#[derive(Default)]
pub(crate) struct Deltas {
    sent: state::Baselines<Option<state::Packed>>,
    reported: state::Baselines<Reported>,
    /// The last sample of ours the server decoded.
    acked: u32,
    views: state::Baselines<state::Seen>,
    /// The newest view decoded.
    newest: u32,
}

impl Deltas {
    /// The bytes of a sync: the sample against the last one the server decoded, when it is
    /// still kept, and the reports of the entities `simulated` that changed since then.
    pub(crate) fn sync(
        &mut self,
        epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
    ) -> Vec<u8> {
        let sample = pose.map(state::Packed::pack);
        self.sent.keep(sequence, sample);
        let base = self
            .sent
            .get(self.acked)
            .filter(|_| self.acked != 0 && self.acked != sequence)
            .flatten();
        let confirmed = (self.acked != 0)
            .then(|| self.reported.get(self.acked))
            .flatten()
            .unwrap_or_default();
        let reports: Vec<entity::Report> = simulated
            .iter()
            .filter(|report| confirmed.get(&report.id) != Some(&(report.generation, report.body)))
            .take(state::MAX_REPORTS)
            .copied()
            .collect();
        // What the server has once it confirms this sync: what it had, and these.
        let mut after: Reported = simulated
            .iter()
            .filter_map(|report| Some((report.id, *confirmed.get(&report.id)?)))
            .collect();
        for report in &reports {
            after.insert(report.id, (report.generation, report.body));
        }
        self.reported.keep(sequence, after);
        state::Sync {
            epoch,
            sequence,
            ack: self.newest,
            base: self.acked,
            sample,
            reports,
        }
        .encode(base.as_ref())
    }

    /// Read a view's bytes. An older view than the newest is still read (its samples are history).
    pub(crate) fn view(&mut self, bytes: &[u8]) -> Result<Update, Error> {
        let view = state::View::decode(bytes, |number| self.views.get(number))?;
        let before = (view.base != 0)
            .then(|| self.views.get(view.base))
            .flatten();
        let seen = view.seen(before.as_ref());
        let entities = seen
            .entities
            .iter()
            .map(|(id, packed)| entity::Shared::read(*id, packed))
            .collect::<Result<Vec<_>, Error>>()?;
        self.views.keep(view.number, seen);
        if motion::newer(view.number, self.newest) || self.newest == 0 {
            self.newest = view.number;
        }
        if view.ack != 0 && (self.acked == 0 || motion::newer(view.ack, self.acked)) {
            self.acked = view.ack;
        }
        let players = view
            .players
            .iter()
            .map(|(id, sample)| {
                Ok((
                    *id,
                    match sample {
                        Some(sample) => Some(sample.unpack()?),
                        None => None,
                    },
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(Update {
            time: view.time,
            revision: view.revision,
            world_epoch: view.epoch,
            players,
            entities,
        })
    }

    /// The seat was taken back: the server kept none of this.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub revision: u64,
    pub world_epoch: u64,
    pub capacity: usize,
    pub players: Vec<Player>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("invalid session message")]
    BadFrame,
    #[error("incompatible session protocol")]
    Version,
    #[error("invalid player name (1–20 letters, digits, hyphens or underscores)")]
    Name,
    #[error("invalid session key")]
    Key,
    #[error("Keep launcher open to play online.")]
    Launcher,
    #[error("You were removed from this server by an administrator.")]
    Kicked,
    #[error("This account is banned from this server.")]
    Banned,
    #[error("the server is full")]
    Full,
    #[error("the sign-in ticket is not valid or has expired")]
    Ticket,
    #[error("script event rate exceeded")]
    Rate,
    #[error("script resource is unavailable")]
    Resource,
    #[error("Your game did not leave the story for free roam. Restart it from the launcher.")]
    Story,
}

impl Error {
    /// The word sent after `ERROR` on the wire.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Io(_) | Self::BadFrame => "frame",
            Self::Version => "version",
            Self::Name => "name",
            Self::Key => "key",
            Self::Launcher => "launcher",
            Self::Kicked => "kicked",
            Self::Banned => "banned",
            Self::Full => "full",
            Self::Ticket => "ticket",
            Self::Rate => "rate",
            Self::Resource => "resource",
            Self::Story => "story",
        }
    }

    /// Read the word after `ERROR`. An unknown code reads as a bad frame.
    pub fn from_code(value: &str) -> Self {
        match value {
            "version" => Self::Version,
            "name" => Self::Name,
            "key" => Self::Key,
            "launcher" => Self::Launcher,
            "kicked" => Self::Kicked,
            "banned" => Self::Banned,
            "full" => Self::Full,
            "ticket" => Self::Ticket,
            "rate" => Self::Rate,
            "resource" => Self::Resource,
            "story" => Self::Story,
            _ => Self::BadFrame,
        }
    }
}

fn word(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

/// 1 to 20 ASCII letters, digits, hyphens or underscores.
pub fn validate_name(value: &str) -> Result<(), Error> {
    if word(value, 20) {
        Ok(())
    } else {
        Err(Error::Name)
    }
}

/// A launcher sign-in ticket (`t1.<id>.<expiry>.<mac>`): letters, digits and
/// dots, at most 128. The server checks what it says.
pub fn validate_ticket(value: &str) -> Result<(), Error> {
    if !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.')
    {
        Ok(())
    } else {
        Err(Error::Ticket)
    }
}

/// Empty (an open LAN lobby) or 16 to 64 of the characters a name allows.
pub fn validate_key(value: &str) -> Result<(), Error> {
    if value.is_empty() || (value.len() >= 16 && word(value, 64)) {
        Ok(())
    } else {
        Err(Error::Key)
    }
}

/// One TCP connection carrying newline-terminated ASCII frames of at most
/// `FRAME_LIMIT` bytes, used by both ends.
pub struct Wire(BufReader<TcpStream>);

impl Wire {
    /// Hand off a one-shot connection after reading its initial request line.
    /// Buffered input is discarded; callers must not resume the session protocol.
    pub fn into_inner(self) -> TcpStream {
        self.0.into_inner()
    }
    pub fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nodelay(true)?;
        socket.set_write_timeout(Some(FRAME_TIMEOUT))?;
        Ok(Self(BufReader::new(socket)))
    }

    pub fn read(&mut self) -> Result<String, Error> {
        let start = Instant::now();
        let mut frame = Vec::new();
        loop {
            let time_left = FRAME_TIMEOUT
                .checked_sub(start.elapsed())
                .filter(|time| !time.is_zero())
                .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
            self.0
                .get_ref()
                .set_read_timeout(Some(time_left.max(Duration::from_millis(1))))?;
            let input = self.0.fill_buf()?;
            if input.is_empty() {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            let end = input.iter().position(|&b| b == b'\n');
            let chunk = end.map_or(input, |i| &input[..i]);
            if chunk.len() > FRAME_LIMIT.saturating_sub(frame.len()) || !chunk.is_ascii() {
                return Err(Error::BadFrame);
            }
            frame.extend_from_slice(chunk);
            let consumed = chunk.len() + usize::from(end.is_some());
            self.0.consume(consumed);
            if end.is_some() {
                return String::from_utf8(frame).map_err(|_| Error::BadFrame);
            }
        }
    }

    pub fn write(&mut self, frame: &str) -> Result<(), Error> {
        if frame.len() > FRAME_LIMIT || !frame.is_ascii() || frame.contains('\n') {
            return Err(Error::BadFrame);
        }
        let socket = self.0.get_mut();
        socket.write_all(frame.as_bytes())?;
        socket.write_all(b"\n")?;
        Ok(())
    }

    /// Read the `length` raw bytes that follow a `DATA` or `PUSH` frame.
    pub fn read_bytes(&mut self, length: usize) -> Result<Vec<u8>, Error> {
        use std::io::Read as _;
        if length > MAX_DATA {
            return Err(Error::BadFrame);
        }
        self.0.get_ref().set_read_timeout(Some(FRAME_TIMEOUT))?;
        let mut bytes = vec![0; length];
        self.0.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Write `frame` and the raw bytes it announces.
    pub fn write_with_bytes(&mut self, frame: &str, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > MAX_DATA {
            return Err(Error::BadFrame);
        }
        self.write(frame)?;
        self.0.get_mut().write_all(bytes)?;
        Ok(())
    }

    /// Read `DATA <length>` and its bytes (or the `ERROR` sent instead).
    pub fn read_data(&mut self) -> Result<Vec<u8>, Error> {
        let frame = self.read()?;
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("ERROR") => return Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
            Some("DATA") => {}
            _ => return Err(Error::BadFrame),
        }
        let length: usize = parse_field(fields.next())?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        self.read_bytes(length)
    }
}

/// The most raw bytes one frame may be followed by: a blob chunk or a packet.
pub const MAX_DATA: usize = if resource::ui::BLOB_CHUNK > packet::MAX_PACKET {
    resource::ui::BLOB_CHUNK
} else {
    packet::MAX_PACKET
};

pub struct Connection {
    datagrams: Option<datagram::Client>,
    deltas: Deltas,
    wire: Wire,
    pub player_id: PlayerId,
    address: SocketAddr,
    /// The secret that takes this seat back after the connection drops,
    /// chosen by the server. Never logged or shown.
    token: String,
}

/// A session token is opaque to the client: one word of at most 64 ASCII
/// letters, digits, hyphens or underscores, sent back exactly as received.
fn check_token(value: &str) -> Result<(), Error> {
    if word(value, 64) {
        Ok(())
    } else {
        Err(Error::BadFrame)
    }
}

/// Read `JOINED <id> <token>`, or the `ERROR` sent instead.
fn parse_joined(frame: &str) -> Result<(PlayerId, String), Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => return Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
        Some("JOINED") => {}
        _ => return Err(Error::BadFrame),
    }
    let id = PlayerId(parse_field(fields.next())?);
    let token = fields.next().ok_or(Error::BadFrame)?;
    check_token(token)?;
    if fields.next().is_some() {
        return Err(Error::BadFrame);
    }
    Ok((id, token.to_owned()))
}

impl Connection {
    /// Opaque credential for an authenticated companion channel. Never log it
    /// or send it to any address other than this connection's server.
    pub fn channel_identity(&self) -> (SocketAddr, &str, &str) {
        (self.address, VERSION, &self.token)
    }
    /// Join the server at `address`. A server of another protocol version
    /// refuses with `Error::Version`.
    pub fn join(address: SocketAddr, name: &str, key: &str) -> Result<Self, Error> {
        Self::join_as(address, name, key, None)
    }

    /// [`Connection::join`] with the launcher's sign-in ticket. A server with
    /// player profiles checks it and shows the profile's name instead of
    /// `name`; a bad or expired ticket is refused with `Error::Ticket`.
    pub fn join_as(
        address: SocketAddr,
        name: &str,
        key: &str,
        ticket: Option<&str>,
    ) -> Result<Self, Error> {
        Self::join_with_launcher(address, name, key, ticket, None)
    }
    pub fn join_with_launcher(
        address: SocketAddr,
        name: &str,
        key: &str,
        ticket: Option<&str>,
        launcher: Option<&str>,
    ) -> Result<Self, Error> {
        validate_name(name)?;
        validate_key(key)?;
        if let Some(ticket) = ticket {
            validate_ticket(ticket)?;
        }
        let mut wire = Wire::new(TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?)?;
        let key = if key.is_empty() { "-" } else { key };
        let ticket = ticket.map(|t| format!(" {t}")).unwrap_or_default();
        let launcher = match launcher {
            Some(value)
                if value.len() == 67
                    && value.starts_with("l1.")
                    && value[3..].bytes().all(|byte| byte.is_ascii_hexdigit()) =>
            {
                format!(" {value}")
            }
            Some(_) => return Err(Error::Launcher),
            None => String::new(),
        };
        wire.write(&format!(
            "JOIN {VERSION} {PLAYER_ROLE} {name} {key}{ticket}{launcher}"
        ))?;
        let (player_id, token) = parse_joined(&wire.read()?)?;
        Ok(Self {
            datagrams: None,
            deltas: Deltas::default(),
            wire,
            player_id,
            address,
            token,
        })
    }

    /// Take the same seat back on a new connection after this one failed.
    /// The server keeps a dropped seat for a while;
    /// after that this fails and the client must join again. The server
    /// issues a new token each time.
    pub fn resume(&mut self) -> Result<(), Error> {
        let mut wire = Wire::new(TcpStream::connect_timeout(&self.address, CONNECT_TIMEOUT)?)?;
        wire.write(&format!("RESUME {VERSION} {}", self.token))?;
        let (player_id, token) = parse_joined(&wire.read()?)?;
        if player_id != self.player_id {
            return Err(Error::BadFrame);
        }
        self.wire = wire;
        self.token = token;
        self.datagrams = None;
        self.deltas.clear();
        Ok(())
    }

    /// The roster (`POLL`): who is on the server.
    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        self.wire.write("POLL")?;
        parse_snapshot(&self.wire.read()?)
    }

    /// Send this game's player's state (`pose`, numbered `sequence`, in the world of
    /// `world_epoch`) and read the players near it: the views that arrived since the last call,
    /// oldest first. Over UDP an answer arrives later, so a call may return none; over TCP each
    /// call returns the answer to it.
    pub fn synchronize(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
    ) -> Result<Vec<Update>, Error> {
        self.synchronize_with(world_epoch, sequence, pose, &[])
    }

    /// [`Connection::synchronize`] with the state of the entities this game simulates, as the
    /// server last gave them to it (their generation): those that changed since the server last
    /// confirmed a sync are sent, at most [`state::MAX_REPORTS`], in the order given.
    pub fn synchronize_with(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
    ) -> Result<Vec<Update>, Error> {
        let bytes = self.deltas.sync(world_epoch, sequence, pose, simulated);
        // Datagrams that went unanswered too long are dropped for TCP.
        if let Some(mut datagrams) = self.datagrams.take()
            && !datagrams.expired()
        {
            datagrams.send(datagram::MOTION, &bytes)?;
            let mut updates = Vec::new();
            for payload in datagrams.take() {
                // A view whose baseline is gone is skipped; the next one is sent in full.
                if let Ok(update) = self.deltas.view(&payload) {
                    updates.push(update);
                }
            }
            self.datagrams = Some(datagrams);
            return Ok(updates);
        }
        self.wire
            .write_with_bytes(&format!("SYNC {}", bytes.len()), &bytes)?;
        let frame = self.wire.read()?;
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("ERROR") => Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
            Some("VIEW") => {
                let length: usize = parse_field(fields.next())?;
                if fields.next().is_some() || length > FRAME_LIMIT {
                    return Err(Error::BadFrame);
                }
                let bytes = self.wire.read_bytes(length)?;
                Ok(vec![self.deltas.view(&bytes)?])
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// Report that the title is in the world of `world_epoch` in free roam: the
    /// game's story is ended. Until it has, the server sends this client no
    /// other player's motion and ignores its own.
    /// Tell the server this game is still there. The server ends a connection that stays
    /// quiet for a frame's time ([`FRAME_TIMEOUT`]); while the players' state goes over UDP,
    /// nothing else may use this one for longer, so call it every [`KEEPALIVE_EVERY`].
    pub fn keep_alive(&mut self) -> Result<(), Error> {
        self.wire.write("KEEPALIVE")?;
        self.acknowledged()
    }

    pub fn report_loaded(&mut self, world_epoch: u64) -> Result<(), Error> {
        self.wire
            .write(&format!("LOADED {world_epoch} {FREE_ROAM}"))?;
        self.acknowledged()
    }

    /// Open the push stream: what the server sends this player on its own (events, packets)
    /// arrives on the [`Listener`] as soon as the server has it. Open it again after
    /// [`Connection::resume`]: a stream ends when its seat is taken back.
    pub fn listen(&self) -> Result<Listener, Error> {
        Listener::open(self.address, &self.token)
    }

    /// Send the server a packet (`PUSH`).
    pub fn push(&mut self, packet: &packet::ToServer) -> Result<(), Error> {
        self.push_all(std::slice::from_ref(packet)).map(|_| ())
    }

    /// Send the server as many of `packets` as fit in one `PUSH`, in order; how many went.
    pub fn push_all(&mut self, packets: &[packet::ToServer]) -> Result<usize, Error> {
        let mut bytes = Vec::new();
        let mut sent = 0;
        for packet in packets {
            let encoded = packet.encode()?;
            if sent > 0 && bytes.len() + 1 + encoded.len() > packet::MAX_PACKET {
                break;
            }
            if sent > 0 {
                bytes.push(b'\n');
            }
            bytes.extend_from_slice(&encoded);
            sent += 1;
        }
        if sent == 0 {
            return Ok(0);
        }
        self.wire
            .write_with_bytes(&format!("PUSH {}", bytes.len()), &bytes)?;
        self.acknowledged().map(|()| sent)
    }

    fn acknowledged(&mut self) -> Result<(), Error> {
        match self.wire.read()?.as_str() {
            "OK" => Ok(()),
            reply => reply
                .strip_prefix("ERROR ")
                .map_or(Err(Error::BadFrame), |code| Err(Error::from_code(code))),
        }
    }
}

/// Read a `STATE` frame (or the `ERROR` sent instead of one).
pub fn parse_snapshot(frame: &str) -> Result<Snapshot, Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => return Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
        Some("STATE") => {}
        _ => return Err(Error::BadFrame),
    }
    if fields.next() != Some(MODE) {
        return Err(Error::BadFrame);
    }
    let revision = parse_field(fields.next())?;
    let world_epoch = parse_field(fields.next())?;
    let capacity = parse_field(fields.next())?;
    let mut players = Vec::new();
    for player in fields {
        let mut parts = player.split(':');
        let id = PlayerId(parse_field(parts.next())?);
        if parts.next() != Some(PLAYER_ROLE) {
            return Err(Error::BadFrame);
        }
        let name = parts.next().ok_or(Error::BadFrame)?;
        validate_name(name)?;
        if parts.next().is_some()
            || players.len() == PLAYER_CEILING
            || players.iter().any(|entry: &Player| entry.id == id)
        {
            return Err(Error::BadFrame);
        }
        players.push(Player {
            id,
            name: name.into(),
            motion: None,
        });
    }
    if !(2..=PLAYER_CEILING).contains(&capacity) || players.len() > capacity {
        return Err(Error::BadFrame);
    }
    Ok(Snapshot {
        revision,
        world_epoch,
        capacity,
        players,
    })
}

/// Parse one whitespace-separated field; a missing or bad field is a bad frame.
pub fn parse_field<T: FromStr>(field: Option<&str>) -> Result<T, Error> {
    field
        .ok_or(Error::BadFrame)?
        .parse()
        .map_err(|_| Error::BadFrame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_carries_an_opaque_token() {
        let token = "0123456789abcdef0123456789abcdef";
        let (id, issued) = parse_joined(&format!("JOINED 7 {token}")).expect("joined");
        assert_eq!((id, issued.as_str()), (PlayerId(7), token));
        assert_eq!(
            parse_joined("JOINED 7 Other_token-1").expect("any word").1,
            "Other_token-1"
        );
        for frame in [
            "JOINED 7",
            "JOINED 7 not/a/word",
            &format!("JOINED 7 {}", "a".repeat(65)),
            &format!("JOINED 7 {token} extra"),
        ] {
            assert!(
                matches!(parse_joined(frame), Err(Error::BadFrame)),
                "{frame}"
            );
        }
        assert!(matches!(parse_joined("ERROR full"), Err(Error::Full)));
        assert!(matches!(
            parse_joined("ERROR host-present"),
            Err(Error::BadFrame)
        ));
    }

    #[test]
    fn state_carries_only_the_players() {
        let snapshot = parse_snapshot("STATE free-roam 3 1 4 1:guest:alpha").unwrap();
        assert_eq!(snapshot.players.len(), 1);
        // What protocol 11 and older added after the players is not part of it any more.
        let event = resource::Event::new("x", vec![]).unwrap().token().unwrap();
        for frame in [
            "STATE free-roam 3 1 4 1:guest:alpha +3".to_string(),
            format!("STATE free-roam 3 1 4 1:guest:alpha ~{event}"),
            "STATE free-roam 3 1 4 1:guest:alpha ^1".to_string(),
            "STATE free-roam 3 1 4 1:guest:alpha *9:40".to_string(),
        ] {
            assert!(parse_snapshot(&frame).is_err(), "{frame}");
        }
    }

    #[test]
    fn frames_may_be_followed_by_raw_bytes() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let payload: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
        let sent = payload.clone();
        let server = std::thread::spawn(move || {
            let mut wire = Wire::new(listener.accept().unwrap().0).unwrap();
            assert_eq!(wire.read().unwrap(), "BLOB x 0");
            wire.write_with_bytes(&format!("DATA {}", sent.len()), &sent)
                .unwrap();
            // A line right after raw bytes is still read as a line.
            wire.write("OK").unwrap();
            assert_eq!(wire.read().unwrap(), "BLOB y 0");
            wire.write("ERROR resource").unwrap();
            assert_eq!(wire.read().unwrap(), "BLOB y 0");
            wire.write(&format!("DATA {}", MAX_DATA + 1)).unwrap();
        });
        let mut wire = Wire::new(TcpStream::connect(address).unwrap()).unwrap();
        wire.write("BLOB x 0").unwrap();
        assert_eq!(wire.read_data().unwrap(), payload);
        assert_eq!(wire.read().unwrap(), "OK");
        wire.write("BLOB y 0").unwrap();
        assert!(matches!(wire.read_data(), Err(Error::Resource)));
        wire.write("BLOB y 0").unwrap();
        assert!(matches!(wire.read_data(), Err(Error::BadFrame)));
        server.join().unwrap();
    }

    #[test]
    fn state_has_one_mode_and_one_role() {
        assert!(parse_snapshot("STATE free-roam 3 1 4 1:guest:alpha").is_ok());
        for bad in [
            "STATE story 3 1 2 1:guest:alpha",
            "STATE free-roam 3 1 4 1:host:alpha",
        ] {
            assert!(matches!(parse_snapshot(bad), Err(Error::BadFrame)), "{bad}");
        }
    }
}

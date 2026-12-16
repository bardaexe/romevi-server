// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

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
    io,
    net::SocketAddr,
    str::FromStr,
    time::{Duration, Instant},
};

/// The transport: QUIC connections, streams and datagrams, the server's key and how a game
/// trusts it.
pub use romevi_quic as quic;
use romevi_quic::{Close, Reason, Trust};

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
/// Everything travels over one QUIC connection a game makes to the server's UDP port (ALPN
/// `romevi/1`, TLS 1.3, the server's key pinned: [`quic::Trust`]). Each conversation is a
/// bidirectional stream the game opens, and its first line says what it is:
///
/// - The control stream: `JOIN 17 guest <name> <key> [ticket] [lease]`, answered `JOINED <id>
///   <token>`; `RESUME 17 <token>` on a new connection takes the same seat back after the last
///   one was lost. One control stream a connection; the connection holds the seat from then on.
/// - `POLL`, answered with `STATE`: the roster (who is on the server, by id and name).
/// - `LOADED <epoch> free-roam`: the title is in that world in free roam, its
///   own story ended (the client ends every game script but its own once the
///   player is in control). Until it says so, the server sends this client no
///   other player's motion, ignores its own and lets no resource spawn it; a
///   `LOADED` without `free-roam` is refused with `ERROR story`, and a player
///   who has not reached free roam within [`FREE_ROAM_WITHIN`] is removed with
///   the same error.
/// - `INSPECT 17 <key>` (on a stream of its own): read the roster without taking a seat.
/// - `RESOURCES`, answered `RESOURCES <count>` and `<name>:<version>` for each running
///   resource (its version is the hash of its page), and `EVENT romevi:spawned <args>`,
///   answered `OK`: the game is in the world after a spawn. A resource's scripts stay on the
///   server; what a game gets of a resource is its page.
/// - `PUSH <length>` followed by packets ([`packet::ToServer`], one a line), answered `OK`.
///
/// The pages' files come on a stream of their own, the files stream ([`Connection::files`]):
/// `FILES 17` (the seat is the connection's), answered `FILES`, and then, one request at a time:
///
/// - `UI <resource>`, answered `UI <size> <hash>`: the index of the resource's page
///   ([`resource::ui::UiIndex`]), or `UI 0 -` when it has none.
/// - `BLOB <hash> <offset>`, answered `DATA <length>` and then `length` raw bytes: a piece
///   (at most [`resource::ui::BLOB_CHUNK`]) of the index or of a page's file, named by its
///   BLAKE3 hash.
///
/// Both ends send the files stream's bytes after those of every other stream
/// ([`files::PRIORITY`]), so a page being downloaded never holds up a request, a push or the
/// players' state. One files stream a connection at a time.
///
/// Players' state goes as QUIC datagrams ([`datagram`]): a game's sync ([`state::Sync`]: its own
/// player's state and the entities it simulates) and the server's view in answer
/// ([`state::View`]: the players and entities near it), in up to nine parts.
///
/// What the server sends a player on its own comes on a second stream, the push stream
/// ([`Connection::listen`]): `LISTEN 17` (the seat is the connection's), answered `LISTENING`,
/// and then, as soon as each is ready, `EVENTS <token>...` (resource events, oldest first, as
/// [`resource::Event::token`] writes them) and `DATA <length>` followed by packets
/// ([`packet::ToClient`], one a line, at most [`packet::MAX_PACKET`] bytes). A stream ends when
/// its seat is taken back on another connection. A server or client of another version answers
/// `ERROR version`, and the client never falls back.
///
/// The server ends a connection with a code ([`quic::Close`]): a kick, a ban, the story, the
/// launcher's lease, the seat taken back elsewhere, the server stopping. A game reads the code as
/// the matching [`Error`] at once, with no request of its own in flight.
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
/// Protocol 17 moves everything onto one QUIC connection on the server's UDP port: TCP is gone.
/// The control and push streams are streams of that connection (`LISTEN` and `VOICEJOIN` carry
/// no token any more), players' state goes only as datagrams with an 8-byte header (no MAC:
/// TLS authenticates them), and `SYNC`/`VIEW` frames, `DATAGRAM`, `KEEPALIVE` and `PING` are
/// gone (the transport keeps the connection alive). The game pins the server's key; the
/// server closes a connection with a code when it removes a player.
/// Phase 6, still 17 (nothing of 17 had shipped): the pages' files (`UI`, `BLOB`) left the
/// control stream for a stream of their own (`FILES`), sent after the others.
/// Protocol 18 adds the game's own UI for server resources ([`ui`]): the server sends a game
/// the interactions it shows, a menu, a dialog, notices and the objective line (`ui.*`), and the
/// game reports what the player used, chose and answered, and once a session what it can show
/// (`ui.support`); an older game would refuse the new packets.
/// Protocols 12, 13, 14 and 15 never shipped; neither did 16 outside its owner's tests. A game
/// and a server talk only when both are 18.
/// The push stream also carries `romevi:features` beside `romevi:world` ([`features`]); a game
/// that does not know it ignores it, and one that does applies nothing without it.
pub const VERSION: &str = "18";
pub mod datagram;
pub mod discovery;
pub mod features;
pub mod files;
pub use files::{Files, FilesLink};
pub mod memory;
pub mod natives;
pub mod packet;
pub mod push;
pub use push::{Listener, Pushed};
mod wire;
pub use wire::{Duplex, Wire};
pub mod shared_world;
pub mod ui;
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
    Io(io::Error),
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
    /// The server's key is not the one the game was given for it (the pin).
    #[error(
        "This server's identity does not match what the ROME VI portal lists. You were not connected. Try again in a minute; if it stays, tell the server's owner."
    )]
    Identity,
}

/// An I/O error; one that ended a QUIC connection reads as what ended it: the server's close
/// code (a kick, a ban, the story, the launcher, too many connections), the server's key not
/// being the pinned one, or no common protocol. Anything else stays [`Error::Io`].
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        let known = Reason::of(&error).and_then(|reason| match reason {
            Reason::Identity => Some(Self::Identity),
            Reason::Version => Some(Self::Version),
            reason => match reason.close()? {
                Close::Kicked => Some(Self::Kicked),
                Close::Banned => Some(Self::Banned),
                Close::Story => Some(Self::Story),
                Close::Launcher => Some(Self::Launcher),
                Close::Full => Some(Self::Full),
                Close::Left | Close::Replaced | Close::Stopping => None,
            },
        });
        known.unwrap_or(Self::Io(error))
    }
}

impl From<Reason> for Error {
    fn from(reason: Reason) -> Self {
        io::Error::from(reason).into()
    }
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
            Self::Identity => "identity",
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
            "identity" => Self::Identity,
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

/// The most raw bytes one frame may be followed by: a blob chunk or a packet.
pub const MAX_DATA: usize = if resource::ui::BLOB_CHUNK > packet::MAX_PACKET {
    resource::ui::BLOB_CHUNK
} else {
    packet::MAX_PACKET
};

/// A game's connection to a server: one QUIC connection, its control stream, the `MOTION`
/// lane of its datagrams, and the seat it holds.
pub struct Connection {
    quic: romevi_quic::Connection,
    wire: Wire,
    lane: datagram::Lane,
    deltas: Deltas,
    /// Views that arrived and could not be read, since the connection was made.
    skipped_views: u64,
    pub player_id: PlayerId,
    address: SocketAddr,
    /// Whom the game trusts as this server: the same again when it takes the seat back.
    trust: Trust,
    /// The secret that takes this seat back after the connection drops,
    /// chosen by the server. Never logged or shown.
    token: String,
}

/// A new QUIC connection to `address` (its own endpoint, a socket of the server's address
/// family), trusted as `trust` says.
pub fn connect(address: SocketAddr, trust: Trust) -> Result<romevi_quic::Connection, Error> {
    let endpoint = romevi_quic::Endpoint::client_for(address, romevi_quic::Config::game())?;
    Ok(endpoint.connect(address, trust)?)
}

/// A connection and its control stream.
fn control(address: SocketAddr, trust: Trust) -> Result<(romevi_quic::Connection, Wire), Error> {
    let quic = connect(address, trust)?;
    let wire = Wire::over(quic.open_bi(Some(Instant::now() + CONNECT_TIMEOUT))?)?;
    Ok((quic, wire))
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
    /// Join the server at `address`, a loopback address, trusting whatever key it has (a test,
    /// a tool on the server's own PC). A server of another protocol version refuses with
    /// `Error::Version`.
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
        Self::join_with_launcher(address, Trust::Loopback, name, key, ticket, None)
    }

    /// Join the server at `address`, trusted as `trust` says (the key the launcher was given
    /// for it), with the launcher's sign-in ticket and lease. With the wrong key nothing is
    /// sent and the answer is `Error::Identity`.
    pub fn join_with_launcher(
        address: SocketAddr,
        trust: Trust,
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
        let (quic, mut wire) = control(address, trust)?;
        wire.write(&format!(
            "JOIN {VERSION} {PLAYER_ROLE} {name} {key}{ticket}{launcher}"
        ))?;
        let (player_id, token) = parse_joined(&wire.read()?)?;
        Ok(Self {
            quic,
            wire,
            lane: datagram::Lane::new(Instant::now()),
            deltas: Deltas::default(),
            skipped_views: 0,
            player_id,
            address,
            trust,
            token,
        })
    }

    /// Take the same seat back on a new connection after this one failed.
    /// The server keeps a dropped seat for a while;
    /// after that this fails and the client must join again. The server
    /// issues a new token each time.
    pub fn resume(&mut self) -> Result<(), Error> {
        let (quic, mut wire) = control(self.address, self.trust)?;
        wire.write(&format!("RESUME {VERSION} {}", self.token))?;
        let (player_id, token) = parse_joined(&wire.read()?)?;
        if player_id != self.player_id {
            return Err(Error::BadFrame);
        }
        self.quic = quic;
        self.wire = wire;
        self.token = token;
        self.lane = datagram::Lane::new(Instant::now());
        self.deltas.clear();
        Ok(())
    }

    /// Join on a connection already made (a tool's own endpoint, a test's lossy link): its
    /// server is trusted as the connection proved it. [`Connection::resume`] connects again to
    /// the same address from a new socket.
    pub fn join_over(quic: romevi_quic::Connection, name: &str, key: &str) -> Result<Self, Error> {
        validate_name(name)?;
        validate_key(key)?;
        let address = quic.remote_address().ok_or(Error::Identity)?;
        let trust = quic.server_key().map_or(Trust::Loopback, Trust::Key);
        let mut wire = Wire::over(quic.open_bi(Some(Instant::now() + CONNECT_TIMEOUT))?)?;
        let key = if key.is_empty() { "-" } else { key };
        wire.write(&format!("JOIN {VERSION} {PLAYER_ROLE} {name} {key}"))?;
        let (player_id, token) = parse_joined(&wire.read()?)?;
        Ok(Self {
            quic,
            wire,
            lane: datagram::Lane::new(Instant::now()),
            deltas: Deltas::default(),
            skipped_views: 0,
            player_id,
            address,
            trust,
            token,
        })
    }

    /// Move the connection to a new local port (a new network, a router that forgot it): the
    /// server checks the new path and the seat stays the connection's.
    pub fn rebind(&self) -> Result<(), Error> {
        Ok(self.quic.endpoint().rebind()?)
    }

    /// The server's key, as its connection proved it.
    pub fn server_key(&self) -> Option<quic::Fingerprint> {
        self.quic.server_key()
    }

    /// Why the connection ended, once it has.
    pub fn closed(&self) -> Option<Error> {
        self.quic.closed().map(Error::from)
    }

    /// Open the files stream: the files of the resources' pages (`UI`, `BLOB`), sent after
    /// everything else on the connection. Open it again after [`Connection::resume`]: a stream
    /// belongs to the connection it was opened on.
    pub fn files(&self) -> Result<Files, Error> {
        self.files_link().open()
    }

    /// What opens a files stream on this connection later, from another thread.
    pub fn files_link(&self) -> FilesLink {
        FilesLink(self.quic.clone())
    }

    /// A new stream on this connection for a companion channel (voice): its first line says
    /// what it is, and the seat is the connection's.
    pub fn open_stream(&self) -> Result<quic::Stream, Error> {
        Ok(self.quic.open_bi(Some(Instant::now() + CONNECT_TIMEOUT))?)
    }

    /// The datagrams that arrived: answers to this game's syncs, kept until taken.
    fn receive(&mut self, now: Instant) -> Result<(), Error> {
        while let Some(bytes) = self.quic.try_recv_datagram()? {
            self.lane.incoming(&bytes, now)?;
        }
        Ok(())
    }

    /// The roster (`POLL`): who is on the server.
    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        self.wire.write("POLL")?;
        parse_snapshot(&self.wire.read()?)
    }

    /// Send this game's player's state (`pose`, numbered `sequence`, in the world of
    /// `world_epoch`) and read the players near it: the views that arrived since the last call,
    /// oldest first. Datagrams carry both, so an answer arrives later: a call may return none.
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
        self.send_sync(world_epoch, sequence, pose, simulated)?;
        Ok(self.views())
    }

    /// [`Connection::synchronize_with`], waiting up to `timeout` for the view that answers it
    /// (a tool's or a test's: the game never waits). The sync goes as soon as the lane allows,
    /// again if no answer came within a quarter of a second; the newest view is returned.
    pub fn synchronize_waiting(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
        timeout: Duration,
    ) -> Result<Update, Error> {
        let deadline = Instant::now() + timeout;
        let mut again = Instant::now();
        loop {
            let now = Instant::now();
            if now >= again {
                if self.send_sync(world_epoch, sequence, pose, simulated)? {
                    again = now + Duration::from_millis(250);
                } else {
                    again = now + Duration::from_millis(5);
                }
            }
            if let Some(update) = self.views().pop() {
                return Ok(update);
            }
            if now >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "no view came").into());
            }
            match self.quic.recv_datagram(Some(again.min(deadline))) {
                Ok(bytes) => self.lane.incoming(&bytes, Instant::now())?,
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut && Reason::of(&error).is_none() => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Send this game's state as a sync datagram if the lane allows one now; whether it went.
    fn send_sync(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
    ) -> Result<bool, Error> {
        if let Some(reason) = self.quic.closed() {
            return Err(reason.into());
        }
        let bytes = self.deltas.sync(world_epoch, sequence, pose, simulated);
        let now = Instant::now();
        self.receive(now)?;
        let Some((number, datagram)) = self.lane.outgoing(datagram::MOTION, &bytes, now)? else {
            return Ok(false);
        };
        self.quic.send_datagram(&datagram)?;
        self.lane.sent(datagram::MOTION, number, true, now);
        Ok(true)
    }

    /// The views that arrived since the last call, oldest first.
    fn views(&mut self) -> Vec<Update> {
        read_views(&mut self.deltas, self.lane.take(), &mut self.skipped_views)
    }

    /// How many views arrived and could not be read since the connection was made (a baseline
    /// gone, or what the game refuses in one): the game says so in its log.
    pub fn skipped_views(&self) -> u64 {
        self.skipped_views
    }

    /// Report that the title is in the world of `world_epoch` in free roam: the
    /// game's story is ended. Until it has, the server sends this client no
    /// other player's motion and ignores its own.
    pub fn report_loaded(&mut self, world_epoch: u64) -> Result<(), Error> {
        self.wire
            .write(&format!("LOADED {world_epoch} {FREE_ROAM}"))?;
        self.acknowledged()
    }

    /// Open the push stream: what the server sends this player on its own (events, packets)
    /// arrives on the [`Listener`] as soon as the server has it. Open it again after
    /// [`Connection::resume`]: a stream ends when its seat is taken back.
    pub fn listen(&self) -> Result<Listener, Error> {
        Listener::open(&self.quic)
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

/// Read the views' bytes, oldest first. One that cannot be read is skipped and counted in
/// `skipped`: one whose baseline is gone is followed by one sent in full.
fn read_views(deltas: &mut Deltas, payloads: Vec<Vec<u8>>, skipped: &mut u64) -> Vec<Update> {
    let mut updates = Vec::new();
    for payload in payloads {
        match deltas.view(&payload) {
            Ok(update) => updates.push(update),
            Err(_) => *skipped = skipped.saturating_add(1),
        }
    }
    updates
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
    fn a_closed_connection_reads_as_what_closed_it() {
        let closed = |code: Close| {
            Error::from(Reason::Closed {
                code: code.code().into(),
                reason: String::new(),
            })
        };
        assert!(matches!(closed(Close::Kicked), Error::Kicked));
        assert!(matches!(closed(Close::Banned), Error::Banned));
        assert!(matches!(closed(Close::Story), Error::Story));
        assert!(matches!(closed(Close::Launcher), Error::Launcher));
        assert!(matches!(closed(Close::Full), Error::Full));
        assert!(matches!(Error::from(Reason::Refused), Error::Full));
        assert!(matches!(Error::from(Reason::Identity), Error::Identity));
        assert!(matches!(Error::from(Reason::Version), Error::Version));
        // Left, taken back elsewhere, the server stopping, silence: the connection was lost.
        for code in [Close::Left, Close::Replaced, Close::Stopping] {
            assert!(matches!(closed(code), Error::Io(_)), "{code:?}");
        }
        assert!(matches!(
            Error::from(Reason::TimedOut),
            Error::Io(error) if error.kind() == io::ErrorKind::TimedOut
        ));
        assert_eq!(Error::Identity.code(), "identity");
        assert!(matches!(Error::from_code("identity"), Error::Identity));
    }

    #[test]
    fn a_view_that_cannot_be_read_is_counted() {
        let mut deltas = Deltas::default();
        let mut skipped = 0;
        // Bytes that are no view, and an empty datagram.
        let updates = read_views(&mut deltas, vec![vec![0xFF; 7], Vec::new()], &mut skipped);
        assert!(updates.is_empty());
        assert_eq!(skipped, 2);
        // A view that reads is taken, and counts nothing.
        let view = state::View {
            number: 1,
            time: 10,
            base: 0,
            ack: 0,
            revision: 1,
            epoch: 0,
            players: Vec::new(),
            entities: Vec::new(),
        };
        let updates = read_views(&mut deltas, vec![view.encode(None)], &mut skipped);
        assert_eq!(updates.len(), 1);
        assert_eq!(skipped, 2);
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

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ROME VI's private session protocol, the client side.
//!
//! This crate holds the messages a game and a server exchange, their text and binary forms,
//! and the game's [`Connection`] to one server. The client only reports what its game observes
//! and applies what the server decides; it decides nothing on its own.
//!
//! The dedicated server and every rule it enforces live in `romevi-server`, which depends on
//! this crate (never the other way round). The format functions here are public so the server
//! can share them; they only check that a message is well formed, not whether it is allowed.

/// The transport: QUIC connections, streams and datagrams, the server's key and how a game
/// trusts it.
pub use romevi_quic as quic;
use romevi_quic::{Close, Reason, Trust};
use std::{
    io,
    net::SocketAddr,
    str::FromStr,
    time::{Duration, Instant},
};

pub mod blast;
pub mod bones;
mod inspect;
pub mod resource;
pub use inspect::inspect;
pub mod entity;
mod motion;
pub use motion::{Action, Combat, DRIVER, Gait, MAX_SEAT, Motion, Ride, Transform, action};
pub mod remote;
pub mod state;

/// Where a server listens when its owner sets no address.
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:46060";

/// The version of the session protocol. It is the second word of `JOIN`, `RESUME`, `INSPECT`,
/// `LISTEN` and `FILES`, and the `protocol` a server lists; a game and a server whose versions
/// differ do not talk.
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

/// The longest text frame, in bytes, its newline not counted.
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
/// How long opening a stream on a connection may take (control, files, push, voice, inspect).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How long one whole frame may take to arrive, and how long a write on a [`Wire`] may wait.
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
/// The only game mode: the word `STATE`, the server list and the portal use.
pub const MODE: &str = "free-roam";
/// The role word every player carries in `JOIN` and `STATE`. Protocol 10
/// keeps the field; there is no other role.
pub const PLAYER_ROLE: &str = "guest";

/// A player's number. The server hands it out; a game only reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerId(u64);

impl PlayerId {
    /// The player numbered `value`.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number itself.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The number in decimal, as it appears on the wire (`JOINED`, `STATE`).
impl std::fmt::Display for PlayerId {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}", self.0)
    }
}

/// One entry of a roster.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    /// The player's latest motion as the server keeps it. A roster read from `STATE` never has
    /// one: players' state travels in views.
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
    /// A view that cannot be read changes nothing.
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
        self.views.keep(view.number, seen);
        if motion::newer(view.number, self.newest) || self.newest == 0 {
            self.newest = view.number;
        }
        if view.ack != 0 && (self.acked == 0 || motion::newer(view.ack, self.acked)) {
            self.acked = view.ack;
        }
        Ok(Update {
            time: view.time,
            revision: view.revision,
            world_epoch: view.epoch,
            players,
            entities,
        })
    }

    /// Read the datagrams of views that came, oldest first. One that cannot be read (its
    /// baseline is gone, or it carries what this side refuses) is left out and adds one to
    /// `unread`.
    pub(crate) fn read_all(&mut self, datagrams: Vec<Vec<u8>>, unread: &mut u64) -> Vec<Update> {
        let mut updates = Vec::with_capacity(datagrams.len());
        for bytes in datagrams {
            match self.view(&bytes) {
                Ok(update) => updates.push(update),
                Err(_) => *unread = unread.saturating_add(1),
            }
        }
        updates
    }

    /// The seat was taken back: the server kept none of this.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

/// The roster as `STATE` carries it.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Grows each time someone joins or leaves.
    pub revision: u64,
    pub world_epoch: u64,
    /// The server's seats.
    pub capacity: usize,
    /// In the order the frame lists them.
    pub players: Vec<Player>,
}

/// What can go wrong in a session. Each kind but [`Error::Io`] has a fixed message that players
/// and owners see (the owner's guides quote them), and a word on the wire ([`Error::code`]).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The transport failed; one that a server closed with a known code reads as that code's
    /// kind instead (see the `From<io::Error>` conversion).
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
    #[error(
        "This server's identity does not match what the ROME VI portal lists. You were not \
         connected. Try again in a minute; if it stays, tell the server's owner."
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
    /// The word that follows `ERROR` on the wire for this kind. A transport failure has no word
    /// of its own and goes as `frame`.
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

    /// The kind an `ERROR` word names. A word this side does not know, in any case, reads as
    /// [`Error::BadFrame`].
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

/// Whether `value` is `min` to `max` bytes, each an ASCII letter, a digit or one of `extra`.
fn word(value: &str, min: usize, max: usize, extra: &[u8]) -> bool {
    (min..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || extra.contains(&byte))
}

/// A player name: 1 to 20 ASCII letters, digits, `-` or `_`.
pub fn validate_name(value: &str) -> Result<(), Error> {
    if word(value, 1, 20, b"-_") {
        Ok(())
    } else {
        Err(Error::Name)
    }
}

/// A launcher sign-in ticket as the game passes it on: 1 to 128 ASCII letters, digits or `.`.
/// Only the server reads what is inside.
pub fn validate_ticket(value: &str) -> Result<(), Error> {
    if word(value, 1, 128, b".") {
        Ok(())
    } else {
        Err(Error::Ticket)
    }
}

/// A server's guest key: empty for an open server, otherwise 16 to 64 ASCII letters, digits,
/// `-` or `_`.
pub fn validate_key(value: &str) -> Result<(), Error> {
    if value.is_empty() || word(value, 16, 64, b"-_") {
        Ok(())
    } else {
        Err(Error::Key)
    }
}

/// A key as a request carries it: `-` stands for none.
pub(crate) fn key_word(key: &str) -> &str {
    if key.is_empty() { "-" } else { key }
}

/// A launcher lease: `l1.` and 64 hex digits.
fn check_lease(value: &str) -> Result<(), Error> {
    match value.strip_prefix("l1.") {
        Some(digits) if digits.len() == 64 && digits.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Ok(())
        }
        _ => Err(Error::Launcher),
    }
}
/// The most raw bytes one frame may be followed by: a blob chunk or a packet.
pub const MAX_DATA: usize = if resource::ui::BLOB_CHUNK > packet::MAX_PACKET {
    resource::ui::BLOB_CHUNK
} else {
    packet::MAX_PACKET
};

/// A game's seat on one server: the QUIC connection, its control stream, the datagram lane of
/// players' state and what the deltas of that state build on.
pub struct Connection {
    quic: romevi_quic::Connection,
    /// The control stream: requests and their answers, one at a time.
    wire: Wire,
    /// The `MOTION` lane of the connection's datagrams.
    lane: datagram::Lane,
    deltas: Deltas,
    /// Views that came and could not be read, since the connection was made.
    unread_views: u64,
    /// The seat's number, as the server gave it.
    pub player_id: PlayerId,
    address: SocketAddr,
    /// How the server was trusted, so that [`Connection::resume`] trusts the same key again.
    trust: Trust,
    /// What takes the seat back after the connection is lost. Secret: it goes only to this
    /// server, in `RESUME`, and is never logged or shown.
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

/// A session token as the game keeps it: opaque, one word of 1 to 64 ASCII letters, digits,
/// `-` or `_`, sent back exactly as it came.
fn check_token(value: &str) -> Result<(), Error> {
    if word(value, 1, 64, b"-_") {
        Ok(())
    } else {
        Err(Error::BadFrame)
    }
}

/// The server's answer to `JOIN` or `RESUME`: `JOINED <id> <token>`, or the `ERROR` that
/// refuses the seat.
fn parse_joined(frame: &str) -> Result<(PlayerId, String), Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        Some("JOINED") => {
            let id = PlayerId::new(parse_field(fields.next())?);
            let token = fields.next().ok_or(Error::BadFrame)?;
            check_token(token)?;
            if fields.next().is_some() {
                return Err(Error::BadFrame);
            }
            Ok((id, token.to_owned()))
        }
        _ => Err(Error::BadFrame),
    }
}

/// Write a request on a control stream and read the server's answer to it.
fn ask(wire: &mut Wire, request: &str) -> Result<String, Error> {
    wire.write(request)?;
    wire.read()
}

impl Connection {
    /// Join a server on this PC (a test, or a tool beside the server), with no ticket.
    pub fn join(address: SocketAddr, name: &str, key: &str) -> Result<Self, Error> {
        Self::join_as(address, name, key, None)
    }

    /// Join a server on this PC with an optional sign-in ticket. The server's key is taken as it
    /// comes ([`Trust::Loopback`], which the transport allows on loopback addresses only).
    pub fn join_as(
        address: SocketAddr,
        name: &str,
        key: &str,
        ticket: Option<&str>,
    ) -> Result<Self, Error> {
        Self::join_with_launcher(address, Trust::Loopback, name, key, ticket, None)
    }

    /// Join the server at `address`, trusted as `trust` says, as `name` with the guest `key`,
    /// an optional sign-in `ticket` and an optional launcher lease (`l1.` and 64 hex digits).
    /// Everything is checked before anything is connected.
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
        if let Some(lease) = launcher {
            check_lease(lease)?;
        }
        let (quic, mut wire) = control(address, trust)?;
        let mut request = format!("JOIN {VERSION} {PLAYER_ROLE} {name} {}", key_word(key));
        // The server tells a lease from a ticket by its `l1.` prefix.
        for extra in [ticket, launcher].into_iter().flatten() {
            request.push(' ');
            request.push_str(extra);
        }
        let (player_id, token) = parse_joined(&ask(&mut wire, &request)?)?;
        Ok(Self::seated(quic, wire, player_id, address, trust, token))
    }

    /// A connection that just took its seat.
    fn seated(
        quic: romevi_quic::Connection,
        wire: Wire,
        player_id: PlayerId,
        address: SocketAddr,
        trust: Trust,
        token: String,
    ) -> Self {
        Self {
            quic,
            wire,
            lane: datagram::Lane::new(Instant::now()),
            deltas: Deltas::default(),
            unread_views: 0,
            player_id,
            address,
            trust,
            token,
        }
    }

    /// Take the same seat back on a new connection after this one was lost. The server keeps a
    /// dropped seat for [`RECONNECT_WINDOW`]; after that this fails and the game joins again.
    /// On failure the connection is left as it was. Streams of the old connection (push,
    /// files) are their owners' to open again.
    pub fn resume(&mut self) -> Result<(), Error> {
        let (quic, mut wire) = control(self.address, self.trust)?;
        let answer = ask(&mut wire, &format!("RESUME {VERSION} {}", self.token))?;
        let (player_id, token) = parse_joined(&answer)?;
        if player_id != self.player_id {
            return Err(Error::BadFrame);
        }
        // Every resume gives a new token; the old one is spent.
        self.quic = quic;
        self.wire = wire;
        self.token = token;
        self.lane = datagram::Lane::new(Instant::now());
        self.deltas.clear();
        Ok(())
    }

    /// Join on a QUIC connection the caller made (a tool's own endpoint, a test's lossy link),
    /// with no ticket and no lease. A later [`Connection::resume`] trusts the key this
    /// connection proved.
    pub fn join_over(quic: romevi_quic::Connection, name: &str, key: &str) -> Result<Self, Error> {
        validate_name(name)?;
        validate_key(key)?;
        let address = quic.remote_address().ok_or(Error::Identity)?;
        let trust = quic.server_key().map_or(Trust::Loopback, Trust::Key);
        let mut wire = Wire::over(quic.open_bi(Some(Instant::now() + CONNECT_TIMEOUT))?)?;
        let request = format!("JOIN {VERSION} {PLAYER_ROLE} {name} {}", key_word(key));
        let (player_id, token) = parse_joined(&ask(&mut wire, &request)?)?;
        Ok(Self::seated(quic, wire, player_id, address, trust, token))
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

    /// The roster as the server has it now (`POLL`, answered `STATE`).
    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        parse_snapshot(&ask(&mut self.wire, "POLL")?)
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
        let datagrams = self.lane.take();
        self.deltas.read_all(datagrams, &mut self.unread_views)
    }

    /// The views from the server that could not be read, in all, since this connection was
    /// made; it only grows. The game's log reports them.
    pub fn skipped_views(&self) -> u64 {
        self.unread_views
    }

    /// Tell the server the game is in the world of `world_epoch` in free roam, its story ended
    /// (`LOADED <epoch> free-roam`). Until a game says so, the server sends it no other player
    /// and ignores its state.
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

    /// The server's answer to a request that is either done or refused: `OK`, or `ERROR <code>`.
    fn acknowledged(&mut self) -> Result<(), Error> {
        let frame = self.wire.read()?;
        if frame == "OK" {
            return Ok(());
        }
        // A code followed by more words is not a code this side knows.
        Err(frame
            .strip_prefix("ERROR ")
            .map_or(Error::BadFrame, Error::from_code))
    }
}

/// Read a `STATE` frame (the answer to `POLL` and `INSPECT`), or the `ERROR` sent instead:
/// `STATE free-roam <revision> <world_epoch> <capacity> [<id>:guest:<name>]...`.
pub fn parse_snapshot(frame: &str) -> Result<Snapshot, Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("STATE") => {}
        Some("ERROR") => return Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        _ => return Err(Error::BadFrame),
    }
    if fields.next() != Some(MODE) {
        return Err(Error::BadFrame);
    }
    let revision = parse_field(fields.next())?;
    let world_epoch = parse_field(fields.next())?;
    let capacity: usize = parse_field(fields.next())?;
    let mut players: Vec<Player> = Vec::new();
    for field in fields {
        if players.len() == PLAYER_CEILING {
            return Err(Error::BadFrame);
        }
        let mut parts = field.split(':');
        let id = PlayerId::new(parse_field(parts.next())?);
        if parts.next() != Some(PLAYER_ROLE) {
            return Err(Error::BadFrame);
        }
        let name = parts.next().ok_or(Error::BadFrame)?;
        if parts.next().is_some() || players.iter().any(|player| player.id == id) {
            return Err(Error::BadFrame);
        }
        validate_name(name)?;
        players.push(Player {
            id,
            name: name.to_owned(),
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

/// One field of a frame: missing or unreadable as `T`, the frame is malformed.
pub fn parse_field<T: FromStr>(field: Option<&str>) -> Result<T, Error> {
    field
        .and_then(|field| field.parse().ok())
        .ok_or(Error::BadFrame)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn views_that_cannot_be_read_are_counted_and_change_nothing() {
        let mut deltas = Deltas::default();
        let mut unread = 0u64;
        let first = state::View {
            number: 4,
            time: 500,
            base: 0,
            ack: 0,
            revision: 2,
            epoch: 1,
            players: Vec::new(),
            entities: Vec::new(),
        };
        let read = deltas.read_all(vec![first.encode(None)], &mut unread);
        assert_eq!(read.len(), 1);
        assert_eq!(unread, 0);
        assert_eq!((deltas.newest, deltas.acked), (4, 0));
        // Garbage, nothing at all, and a delta on a view this side never had.
        let orphan = state::View {
            number: 6,
            base: 5,
            ..first.clone()
        };
        let known = state::Seen::default();
        let junk = vec![vec![0xA5; 9], Vec::new(), orphan.encode(Some(&known))];
        assert!(deltas.read_all(junk, &mut unread).is_empty());
        assert_eq!(unread, 3);
        assert_eq!((deltas.newest, deltas.acked), (4, 0));
        assert!(deltas.views.get(6).is_none());
        // The kept view is still a baseline: a delta on it reads, and adds nothing to the count.
        let next = state::View {
            number: 7,
            base: 4,
            ..first.clone()
        };
        let base = deltas.views.get(4);
        let read = deltas.read_all(vec![next.encode(base.as_ref())], &mut unread);
        assert_eq!(read.len(), 1);
        assert_eq!(unread, 3);
        assert_eq!(deltas.newest, 7);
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

    #[test]
    fn joined_carries_an_opaque_token() {
        let token = "0123456789abcdef0123456789ABCDEF";
        let (id, kept) = parse_joined(&format!("JOINED 7 {token}")).unwrap();
        assert_eq!((id, kept.as_str()), (PlayerId::new(7), token));
        // Whatever word the server picks is sent back as it is.
        let (_, kept) = parse_joined("JOINED 7 some_Token-2").unwrap();
        assert_eq!(kept, "some_Token-2");
        for bad in [
            "JOINED 7".to_string(),
            "JOINED 7 a/b".to_string(),
            format!("JOINED 7 {}", "a".repeat(65)),
            format!("JOINED 7 {token} extra"),
            "JOINED x token".to_string(),
            "WELCOME 7 token".to_string(),
            String::new(),
        ] {
            assert!(matches!(parse_joined(&bad), Err(Error::BadFrame)), "{bad}");
        }
        assert!(matches!(parse_joined("ERROR full"), Err(Error::Full)));
        assert!(matches!(
            parse_joined("ERROR host-present"),
            Err(Error::BadFrame)
        ));
        assert!(matches!(parse_joined("ERROR"), Err(Error::BadFrame)));
        assert_eq!(PlayerId::new(42).to_string(), "42");
        assert_eq!(PlayerId::new(42).get(), 42);
    }

    #[test]
    fn names_keys_and_tickets_are_checked_at_their_bounds() {
        assert!(validate_name(&"a".repeat(20)).is_ok());
        assert!(validate_name("Ana_b-1").is_ok());
        for bad in [
            "a".repeat(21),
            String::new(),
            "two words".into(),
            "é".into(),
        ] {
            assert!(matches!(validate_name(&bad), Err(Error::Name)), "{bad}");
        }
        for good in [
            String::new(),
            "k".repeat(16),
            "k".repeat(64),
            "key-of_16-chars-".into(),
        ] {
            assert!(validate_key(&good).is_ok(), "{good}");
        }
        for bad in [
            "k".repeat(15),
            "k".repeat(65),
            format!("{}.", "k".repeat(16)),
        ] {
            assert!(matches!(validate_key(&bad), Err(Error::Key)), "{bad}");
        }
        assert!(validate_ticket(&"t".repeat(128)).is_ok());
        assert!(validate_ticket("t1.12.1700000000.abcDEF").is_ok());
        for bad in ["t".repeat(129), String::new(), "t1-12".into()] {
            assert!(matches!(validate_ticket(&bad), Err(Error::Ticket)), "{bad}");
        }
    }

    #[test]
    fn error_words_go_both_ways() {
        let kinds = [
            Error::Version,
            Error::Name,
            Error::Key,
            Error::Launcher,
            Error::Kicked,
            Error::Banned,
            Error::Full,
            Error::Ticket,
            Error::Rate,
            Error::Resource,
            Error::Story,
            Error::Identity,
        ];
        for kind in kinds {
            let back = Error::from_code(kind.code());
            assert_eq!(
                std::mem::discriminant(&back),
                std::mem::discriminant(&kind),
                "{}",
                kind.code()
            );
        }
        for word in [
            "frame",
            "bad-frame",
            "accounts-off",
            "host-present",
            "",
            "FULL",
        ] {
            assert!(matches!(Error::from_code(word), Error::BadFrame), "{word}");
        }
        assert_eq!(Error::BadFrame.code(), "frame");
        assert_eq!(Error::Io(io::ErrorKind::Other.into()).code(), "frame");
    }

    #[test]
    fn a_roster_is_bounded() {
        let roster = |capacity: usize, players: &str| {
            parse_snapshot(&format!("STATE free-roam 1 2 {capacity} {players}"))
        };
        let snapshot = roster(128, "5:guest:b 3:guest:a").unwrap();
        assert_eq!(
            (snapshot.revision, snapshot.world_epoch, snapshot.capacity),
            (1, 2, 128)
        );
        let ids: Vec<u64> = snapshot.players.iter().map(|p| p.id.get()).collect();
        assert_eq!(ids, [5, 3]);
        assert!(snapshot.players.iter().all(|p| p.motion.is_none()));
        assert!(roster(2, "").unwrap().players.is_empty());
        for (capacity, players) in [
            (1, ""),
            (129, ""),
            (2, "1:guest:a 2:guest:b 3:guest:c"),
            (4, "1:guest:a 1:guest:b"),
            (4, "1:guest:a:x"),
            (4, "1:guest"),
            (4, "x:guest:a"),
        ] {
            assert!(
                matches!(roster(capacity, players), Err(Error::BadFrame)),
                "{capacity} {players}"
            );
        }
        let many: Vec<String> = (1..=129).map(|id| format!("{id}:guest:p{id}")).collect();
        assert!(matches!(roster(128, &many.join(" ")), Err(Error::BadFrame)));
        assert!(roster(128, &many[..128].join(" ")).is_ok());
        assert!(matches!(roster(4, "1:guest:bad!name"), Err(Error::Name)));
        assert!(matches!(parse_snapshot("ERROR banned"), Err(Error::Banned)));
        assert!(matches!(parse_snapshot(""), Err(Error::BadFrame)));
        assert!(matches!(
            parse_snapshot("STATE free-roam 1 2"),
            Err(Error::BadFrame)
        ));
    }

    #[test]
    fn a_malformed_lease_is_refused_before_connecting() {
        // Nothing listens there: a connection attempt would fail with `Io`.
        let nowhere: SocketAddr = "127.0.0.1:9".parse().unwrap();
        for lease in [
            format!("l1.{}", "a".repeat(63)),
            format!("l1.{}", "g".repeat(64)),
            format!("l2.{}", "a".repeat(64)),
            format!("l1.{}", "a".repeat(65)),
        ] {
            let joined = Connection::join_with_launcher(
                nowhere,
                Trust::Loopback,
                "ana",
                "",
                None,
                Some(&lease),
            );
            assert!(matches!(joined, Err(Error::Launcher)), "{lease}");
        }
        let bad_name = Connection::join_with_launcher(nowhere, Trust::Loopback, "", "", None, None);
        assert!(matches!(bad_name, Err(Error::Name)));
        let bad_ticket =
            Connection::join_with_launcher(nowhere, Trust::Loopback, "ana", "", Some("a-b"), None);
        assert!(matches!(bad_ticket, Err(Error::Ticket)));
        assert!(check_lease(&format!("l1.{}", "aB3".repeat(21) + "f")).is_ok());
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::{io, net::SocketAddr, str::FromStr, time::{Duration, Instant}};
/// The transport: QUIC connections, streams and datagrams, the server's key and how a game
/// trusts it.
pub use romevi_quic as quic;
use romevi_quic::{Close, Reason, Trust};

pub mod blast;
pub mod bones;
pub mod resource; // B-a stub
mod inspect; // B-a stub
pub use inspect::inspect; // B-a stub
pub mod entity;
mod motion; // B-a stub
pub use motion::{Action, Combat, DRIVER, Gait, MAX_SEAT, Motion, Ride, Transform, action};
pub mod remote;
pub mod state;
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:46060"; // B-a §1.2 DEFAULT_ADDRESS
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
pub mod datagram; // B-a stub
pub mod discovery; // B-a stub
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
pub const FRAME_LIMIT: usize = 8192; // B-a §1.2 FRAME_LIMIT
/// The most players a server holds unless its owner raises it (`set max_players`, phase 5).
pub const MAX_PLAYERS: usize = 8; // B-a §1.2 MAX_PLAYERS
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
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3); // B-a §1.2 CONNECT_TIMEOUT
const FRAME_TIMEOUT: Duration = Duration::from_secs(5); // B-a §1.2 FRAME_TIMEOUT
/// The only game mode: the word `STATE`, the server list and the portal use.
pub const MODE: &str = "free-roam";
/// The role word every player carries in `JOIN` and `STATE`. Protocol 10
/// keeps the field; there is no other role.
pub const PLAYER_ROLE: &str = "guest";
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)] pub struct PlayerId(u64); // B-a §1.3 PlayerId
impl PlayerId { pub const fn new(value: u64) -> Self { Self(value) /* B-a §1.3 PlayerId::new (const items call it) */ } pub const fn get(self) -> u64 { panic!("B-a §1.3 PlayerId::get") } }
impl std::fmt::Display for PlayerId { fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { let _ = out; todo!("B-a §1.3 PlayerId::fmt") } }
#[derive(Clone, Debug, PartialEq)] pub struct Player { pub id: PlayerId, pub name: String, pub motion: Option<Motion>, } // B-a §1.4 Player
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

#[derive(Clone, Debug, PartialEq)] pub struct Snapshot { pub revision: u64, pub world_epoch: u64, pub capacity: usize, pub players: Vec<Player>, } // B-a §1.5 Snapshot
#[derive(Debug, thiserror::Error)] pub enum Error { #[error(transparent)] Io(io::Error), #[error("invalid session message")] BadFrame, #[error("incompatible session protocol")] Version, #[error("invalid player name (1–20 letters, digits, hyphens or underscores)")] Name, #[error("invalid session key")] Key, #[error("Keep launcher open to play online.")] Launcher, #[error("You were removed from this server by an administrator.")] Kicked, #[error("This account is banned from this server.")] Banned, #[error("the server is full")] Full, #[error("the sign-in ticket is not valid or has expired")] Ticket, #[error("script event rate exceeded")] Rate, #[error("script resource is unavailable")] Resource, #[error("Your game did not leave the story for free roam. Restart it from the launcher.")] Story, #[error("This server's identity does not match what the ROME VI portal lists. You were not connected. Try again in a minute; if it stays, tell the server's owner.")] Identity, } // B-a §1.6 Error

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
} // B-a stub
impl Error { pub const fn code(&self) -> &'static str { panic!("B-a §1.7 code") } pub fn from_code(value: &str) -> Self { let _ = value; todo!("B-a §1.8 from_code") } }
pub fn validate_name(value: &str) -> Result<(), Error> { let _ = value; todo!("B-a §1.9 validate_name") }
pub fn validate_ticket(value: &str) -> Result<(), Error> { let _ = value; todo!("B-a §1.10 validate_ticket") }
pub fn validate_key(value: &str) -> Result<(), Error> { let _ = value; todo!("B-a §1.11 validate_key") }
/// The most raw bytes one frame may be followed by: a blob chunk or a packet.
pub const MAX_DATA: usize = if resource::ui::BLOB_CHUNK > packet::MAX_PACKET {
    resource::ui::BLOB_CHUNK
} else {
    packet::MAX_PACKET
};
pub struct Connection { quic: romevi_quic::Connection, wire: Wire, lane: datagram::Lane, deltas: Deltas, pub player_id: PlayerId, address: SocketAddr, trust: Trust, token: String, } // B-a §1.14 Connection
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

fn check_token(value: &str) -> Result<(), Error> { let _ = value; todo!("B-a §1.12 check_token") }
fn parse_joined(frame: &str) -> Result<(PlayerId, String), Error> { let _ = frame; todo!("B-a §1.13 parse_joined") }
impl Connection { // B-a stub
    pub fn join(address: SocketAddr, name: &str, key: &str) -> Result<Self, Error> { let _ = (address, name, key); todo!("B-a §1.15 join") }
    pub fn join_as(address: SocketAddr, name: &str, key: &str, ticket: Option<&str>) -> Result<Self, Error> { let _ = (address, name, key, ticket); todo!("B-a §1.16 join_as") }
    pub fn join_with_launcher(address: SocketAddr, trust: Trust, name: &str, key: &str, ticket: Option<&str>, launcher: Option<&str>) -> Result<Self, Error> { let _ = (address, trust, name, key, ticket, launcher); todo!("B-a §1.17 join_with_launcher") }
    pub fn resume(&mut self) -> Result<(), Error> { todo!("B-a §1.18 resume") }
    pub fn join_over(quic: romevi_quic::Connection, name: &str, key: &str) -> Result<Self, Error> { let _ = (quic, name, key); todo!("B-a §1.19 join_over") }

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

    pub fn snapshot(&mut self) -> Result<Snapshot, Error> { todo!("B-a §1.20 snapshot") }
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
        let mut updates = Vec::new();
        for payload in self.lane.take() {
            // A view whose baseline is gone is skipped; the next one is sent in full.
            if let Ok(update) = self.deltas.view(&payload) {
                updates.push(update);
            }
        } // B-a stub
        updates
    } // B-a stub
    pub fn report_loaded(&mut self, world_epoch: u64) -> Result<(), Error> { let _ = world_epoch; todo!("B-a §1.21 report_loaded") }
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

    fn acknowledged(&mut self) -> Result<(), Error> { todo!("B-a §1.22 acknowledged") }
} // B-a stub
pub fn parse_snapshot(frame: &str) -> Result<Snapshot, Error> { let _ = frame; todo!("B-a §1.23 parse_snapshot") }
pub fn parse_field<T: FromStr>(field: Option<&str>) -> Result<T, Error> { let _ = field; todo!("B-a §1.24 parse_field") }
#[cfg(test)] // B-a stub
mod tests { // B-a stub
    use super::*; // B-a stub
    #[test] // B-a stub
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
    fn state_has_one_mode_and_one_role() {
        assert!(parse_snapshot("STATE free-roam 3 1 4 1:guest:alpha").is_ok());
        for bad in [
            "STATE story 3 1 2 1:guest:alpha",
            "STATE free-roam 3 1 4 1:host:alpha",
        ] {
            assert!(matches!(parse_snapshot(bad), Err(Error::BadFrame)), "{bad}");
        }
    }
} // B-a stub

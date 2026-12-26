// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One QUIC connection and its streams: the [`Link`] they share, the seats' connections
//! ([`Links`]), and the first line of a stream that names its conversation.
use crate::{
    app::Hub,
    identity::{temporary, token::key_matches},
    net::control::unspelled,
    net::traffic::{Lane, Metered},
    net::unused::{Activity, admits_stream},
    net::vouched::{Vouch, Vouched},
};
use romevi_link::Stream;
use romevi_quic::Close;
use romevi_session::{Duplex, Error, PlayerId, VERSION, Wire};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Streams served at once by a thread each: a player's control and files streams, its
/// launcher's lease and its capture stream, at the most players the protocol carries, and room
/// for those joining or looking. A push stream has its thread only until its connection's lane
/// writes it, and a capture stream is open only while one of its player's recordings is under
/// way. (Connections are capped by the transport: `romevi_quic::Limits`.)
pub(crate) const MAX_STREAM_WORKERS: usize = 5 * romevi_session::PLAYER_CEILING + 64;

/// Connections open at once beyond two for each player (its game's and its launcher's): games
/// joining, launchers asking for leases, listings and lookups.
pub(crate) const SPARE_CONNECTIONS: usize = 64;

/// Every connection the server takes at once: room for every player the protocol carries
/// ([`romevi_session::PLAYER_CEILING`]), each with a game and a launcher connected, and
/// [`SPARE_CONNECTIONS`]. The slots `sv_maxclients` sets can be raised while the server runs,
/// so the room is the most slots there may be, not the slots of now.
pub(crate) const MOST_CONNECTIONS: usize = 2 * romevi_session::PLAYER_CEILING + SPARE_CONNECTIONS;

/// The shortest time between two requests the server takes on one control stream or one files
/// stream. A request that comes sooner is not refused: it waits until the gap has passed.
pub(crate) const MIN_REQUEST_GAP: Duration = Duration::from_millis(25);

/// The QUIC connection a stream arrived on, and the seat bound to it once `JOIN` or `RESUME`
/// succeeded on its control stream: `LISTEN`, `FILES` and its datagrams act for that seat.
pub(crate) struct Link {
    /// None for a test's in-memory streams.
    pub(crate) quic: Option<romevi_quic::Connection>,
    /// The seat's player and its connection number.
    pub(crate) seat: Mutex<Option<(PlayerId, u64)>>,
    /// A control stream was opened on it (one a connection).
    pub(crate) control: AtomicBool,
    /// A files stream is open on it (one at a time).
    pub(crate) files: AtomicBool,
    /// Whether its asset files stream (`FILES <version> assets`) is open.
    pub(crate) asset_files: AtomicBool,
    /// Whether its capture stream (`CAPTURE <version>`) is open.
    pub(crate) capture: AtomicBool,
    /// Its count toward its player's profile, once it showed a valid ticket and the transport
    /// stopped counting it toward its address ([`Link::vouch_for`]).
    pub(crate) vouch: Mutex<Option<Vouch>>,
    /// A launcher's lease is open on it.
    pub(crate) leased: AtomicBool,
    /// Streams being served on it now ([`InFlight`]).
    pub(crate) streams: AtomicUsize,
    /// Since when no stream was served on it: it connected, or its last stream ended.
    pub(crate) idle_since: Mutex<Instant>,
}

/// One stream served on a [`Link`], counted in [`Link::streams`] for as long as this lives;
/// the last one to end marks the link idle from then.
pub(crate) struct InFlight(Arc<Link>);

impl InFlight {
    pub(crate) fn start(link: &Arc<Link>) -> Self {
        link.streams.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(link))
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let mut idle_since = self.0.idle_since.lock().unwrap_or_else(|e| e.into_inner());
        if self.0.streams.fetch_sub(1, Ordering::AcqRel) == 1 {
            *idle_since = Instant::now();
        }
    }
}

impl Link {
    pub(crate) fn new(quic: Option<romevi_quic::Connection>) -> Self {
        Self {
            quic,
            seat: Mutex::new(None),
            control: AtomicBool::new(false),
            files: AtomicBool::new(false),
            asset_files: AtomicBool::new(false),
            capture: AtomicBool::new(false),
            vouch: Mutex::new(None),
            leased: AtomicBool::new(false),
            streams: AtomicUsize::new(0),
            idle_since: Mutex::new(Instant::now()),
        }
    }

    /// Whether the server knows who is on it: it holds a seat, a launcher's lease, or showed a
    /// sign-in ticket.
    pub(crate) fn known(&self) -> bool {
        self.seat().is_some() || self.leased.load(Ordering::Acquire) || self.vouched()
    }

    /// What the accept loop looks at to find unused connections.
    pub(crate) fn activity(&self, id: u64) -> Activity {
        Activity {
            id,
            streams: self.streams.load(Ordering::Acquire),
            idle_since: *self.idle_since.lock().unwrap_or_else(|e| e.into_inner()),
        }
    }

    /// The connection showed a valid ticket for `profile`: it is counted toward that profile
    /// from now on, not toward its address, unless the profile holds as many connections as
    /// [`crate::net::vouched::PROFILE_CONNECTIONS`] already (then it stays counted by its
    /// address). Once is enough; later calls do nothing.
    pub(crate) fn vouch_for(&self, vouched: &Vouched, profile: u64) {
        let mut vouch = self.vouch.lock().unwrap_or_else(|e| e.into_inner());
        if vouch.is_some() {
            return;
        }
        *vouch = vouched.take(profile);
        if vouch.is_some()
            && let Some(quic) = &self.quic
        {
            quic.vouch();
        }
    }

    /// Whether the connection is counted toward a profile ([`Link::vouch_for`]).
    pub(crate) fn vouched(&self) -> bool {
        self.vouch
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub(crate) fn seat(&self) -> Option<(PlayerId, u64)> {
        *self.seat.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The QUIC connections that hold seats: by the seat's connection number (to close them with a
/// code), and each seat by its connection's id (for its datagrams).
#[derive(Default)]
pub(crate) struct Links {
    pub(crate) by_number: BTreeMap<u64, romevi_quic::Connection>,
    pub(crate) seats: HashMap<u64, (PlayerId, u64)>,
}

/// The reason word a close code goes with: the `ERROR` word of the same thing.
pub(crate) fn word(close: Close) -> &'static str {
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

/// One stream counted in [`Hub::stream_workers`] for as long as this lives, however its
/// serving ends.
pub(crate) struct StreamSlot(Arc<Hub>);

impl StreamSlot {
    /// A slot, unless [`MAX_STREAM_WORKERS`] streams are served already. The count goes up
    /// first, so two streams racing for the last slot cannot both get it; a refused one gives
    /// its count back as it is dropped.
    pub(crate) fn take(shared: &Arc<Hub>) -> Option<Self> {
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

/// One stream `link`'s peer opened, served on a thread of its own. Dropped (which ends it; the
/// connection stays) when the link is not known yet and serves as many streams as
/// [`admits_stream`] allows, or when [`MAX_STREAM_WORKERS`] streams are served already.
pub(crate) fn serve_stream_on(shared: &Arc<Hub>, link: &Arc<Link>, stream: romevi_quic::Stream) {
    if !admits_stream(link.known(), link.streams.load(Ordering::Acquire)) {
        return;
    }
    let Some(slot) = StreamSlot::take(shared) else {
        return;
    };
    let in_flight = InFlight::start(link);
    let link = Arc::clone(link);
    let started = thread::Builder::new()
        .name("romevi-stream".into())
        .spawn(move || {
            // Its bytes are counted on the lane its first line names.
            let metered = Metered::new(Stream::from(stream), Arc::clone(&slot.0.traffic));
            let lane = metered.lane();
            let served = Wire::over(metered)
                .map_err(Error::from)
                .and_then(|mut wire| {
                    let hello = wire.read()?;
                    lane.set(Lane::of_hello(&hello));
                    if hello.split_whitespace().next() == Some("LISTEN") {
                        // Written by the connection's lane: this thread ends here.
                        return slot.0.feed_listener(wire, &hello, &link);
                    }
                    slot.0.serve_stream(wire, &hello, &link)
                });
            if let Err(error) = served
                && !ordinary_end(&error)
            {
                debug!("player", "a stream ended: {error}");
            }
            drop(in_flight);
            drop(slot);
        });
    if let Err(error) = started {
        error!("server", "could not start a stream's thread: {error}");
    }
}

/// The ways a stream ends every day: the other side left, went quiet or lost its connection.
pub(crate) fn ordinary_end(error: &Error) -> bool {
    matches!(error, Error::Io(error) if matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::TimedOut | io::ErrorKind::ConnectionReset
    ))
}

/// Wait until [`MIN_REQUEST_GAP`] has passed since `last`, then take the request now.
pub(crate) fn keep_gap(last: &mut Instant) {
    let due = *last + MIN_REQUEST_GAP;
    let now = Instant::now();
    if now < due {
        thread::sleep(due - now);
    }
    *last = Instant::now();
}

/// The `ERROR` line of `error`.
pub(crate) fn refusal(error: &Error) -> String {
    format!("ERROR {}", error.answer())
}

impl Hub {
    /// The connection numbered `connection` holds its seat now: its QUIC connection is closed
    /// with a code when the seat is taken from it, and its datagrams act for the seat.
    pub(crate) fn bind(&self, link: &Link, id: PlayerId, connection: u64) {
        *link.seat.lock().unwrap_or_else(|e| e.into_inner()) = Some((id, connection));
        if let Some(quic) = &link.quic {
            let mut links = self.links.write().unwrap_or_else(|e| e.into_inner());
            links.seats.insert(quic.id(), (id, connection));
            links.by_number.insert(connection, quic.clone());
        }
    }

    /// `id`'s seat was just bound to `link`: when a sign-in ticket proved its profile, the
    /// connection is counted toward that profile from now on, not toward its address.
    pub(crate) fn vouch_seat(&self, link: &Link, id: PlayerId) {
        let profile = self.world(|lobby| lobby.seats.get(&id).and_then(|seat| seat.profile));
        // A development server's bots have a profile that no ticket proved.
        if let Some(profile) = profile.filter(|profile| !temporary::is(*profile)) {
            link.vouch_for(&self.vouched, profile);
        }
    }

    /// The connection numbered `connection` no longer acts for a seat.
    pub(crate) fn unbind(&self, connection: u64) {
        let mut links = self.links.write().unwrap_or_else(|e| e.into_inner());
        if let Some(quic) = links.by_number.remove(&connection) {
            links.seats.remove(&quic.id());
        }
    }

    /// Close the QUIC connection numbered `connection` with `close`: the game reads why at
    /// once, with no request of its own in flight.
    pub(crate) fn hang_up(&self, connection: u64, close: Close) {
        self.hang_up_saying(connection, close, None);
    }

    /// [`Hub::hang_up`], with `text` for the player after the close's word (`kicked <text>`,
    /// escaped as an `ERROR` line's text is).
    pub(crate) fn hang_up_saying(&self, connection: u64, close: Close, text: Option<&str>) {
        let quic = {
            let mut links = self.links.write().unwrap_or_else(|e| e.into_inner());
            let quic = links.by_number.remove(&connection);
            if let Some(quic) = &quic {
                links.seats.remove(&quic.id());
            }
            quic
        };
        if let Some(quic) = quic {
            let reason = match text {
                Some(text) => format!("{} {}", word(close), romevi_session::text::escape(text)),
                None => word(close).to_owned(),
            };
            quic.close(close.code(), &reason);
        }
    }

    /// The seat a connection's datagrams act for.
    pub(crate) fn seat_of(&self, quic: &romevi_quic::Connection) -> Option<(PlayerId, u64)> {
        self.links
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .seats
            .get(&quic.id())
            .copied()
    }

    /// How long a round trip to `player`'s game takes, as the QUIC connection that holds their
    /// seat estimates it from its own acknowledgements; none when no connection holds it (they
    /// left, their game dropped and has not resumed, or a test's in-memory streams). Reading it
    /// sends nothing. The world's lock is let go before the links' is taken.
    pub(crate) fn player_round_trip(&self, player: PlayerId) -> Option<std::time::Duration> {
        let connection = self.world(|world| {
            world
                .seats
                .get(&player)
                .filter(|seat| seat.left.is_none())
                .map(|seat| seat.connection)
        })?;
        let quic = self
            .links
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .by_number
            .get(&connection)
            .cloned()?;
        quic.rtt()
    }

    /// A stream: its first line, then the conversation it names (the tests' way in; a QUIC
    /// stream reads its first line in [`serve_stream_on`], to count its bytes on its lane).
    #[cfg(test)]
    pub(crate) fn serve_wire<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        link: &Link,
    ) -> Result<(), Error> {
        let hello = wire.read()?;
        self.serve_stream(wire, &hello, link)
    }

    /// The conversation a stream's first line (`hello`) names.
    pub(crate) fn serve_stream<S: Duplex>(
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
            Some("LAUNCHER") => self.serve_launcher(wire, hello, link),
            Some("LISTEN") => self.serve_listen(wire, hello, link),
            Some("FILES") => self.serve_files(wire, hello, link),
            Some("ASSETFILES") => self.serve_asset_files(wire, hello),
            Some("CAPTURE") => self.serve_capture(wire, hello, link),
            Some("INSPECT") => {
                let answer = self.authenticate(hello).and_then(|()| self.state(None));
                match answer {
                    Ok(roster) => wire.write_within(&roster, romevi_session::ROSTER_LIMIT),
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
    pub(crate) fn authenticate(&self, frame: &str) -> Result<(), Error> {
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
}

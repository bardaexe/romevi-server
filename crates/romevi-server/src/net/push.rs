// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A seat's push stream (`LISTEN`): what the server sends a player on its own.
use crate::{
    app::Hub,
    net::connection::{Link, ordinary_end},
    net::traffic::{Lane, Metered},
    resources::service::{Behind, PushReceiver, PushSender, push_channel},
    world::{self, decisions},
};
use romevi_link::Stream;
use romevi_quic::Feed;
use romevi_session::{
    Duplex, Error, FRAME_TIMEOUT, Order, PlayerId, VERSION, Wire, packet::ToClient, push,
};
use std::{
    io,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

/// How often a push stream carries the world's clock (`Order::World`).
pub(crate) const CLOCK_EVERY: Duration = Duration::from_secs(60);

/// What a push stream last sent of the world, to know when to send it again.
#[derive(Default)]
pub(crate) struct WorldSent {
    /// When it was last sent.
    pub(crate) at: Option<Instant>,
    /// The owner's settings, the features and the player's place it was sent for.
    pub(crate) with: Option<(world::Settings, world::features::Features, (u32, u64))>,
    /// Something changed that the read above does not see: send it again.
    pub(crate) stale: bool,
    /// The server's radio station it last sent (`Order::Station`): sent again only when the
    /// owner changes it.
    pub(crate) station: Option<romevi_session::radio::Station>,
    /// When the seat and the settings were last looked at.
    looked: Option<Instant>,
    /// The revision of the player's item rules it last sent: a game that just connected has none,
    /// so only a player who has some is told.
    unlocks: u64,
    /// The rules changed: they are looked at with the next step.
    unlocks_stale: bool,
}

/// What one step of a push stream came to.
enum Step {
    /// A message was written, or noted.
    Took,
    /// None waits.
    Quiet,
    /// The stream is over: its seat is no longer this connection's, or its channel closed.
    Over,
}

/// A push stream as its connection's lane writes it: no thread waits on it.
struct PushFeed {
    hub: Weak<Hub>,
    seat: (PlayerId, u64),
    pushed: PushReceiver,
    world: WorldSent,
    opened: bool,
}

/// The bytes one piece of a push stream aims at.
const PIECE: usize = 64 * KIB;

impl Feed for PushFeed {
    fn fill(&mut self, out: &mut Vec<u8>) -> bool {
        let Some(hub) = self.hub.upgrade() else {
            return false;
        };
        let Ok(mut wire) = Wire::over(Room(std::mem::take(out))) else {
            return false;
        };
        let filled = self.fill_from(&hub, &mut wire);
        *out = wire.into_inner().0;
        hub.traffic.sent(Lane::Pushes, out.len());
        match filled {
            Ok(goes_on) => goes_on,
            Err(error) => {
                if !ordinary_end(&error) {
                    debug!("player", "a push stream ended: {error}");
                }
                false
            }
        }
    }
}

impl PushFeed {
    fn fill_from(&mut self, hub: &Hub, wire: &mut Wire<Room>) -> Result<bool, Error> {
        if !std::mem::replace(&mut self.opened, true) {
            hub.open_pushes(wire, self.seat.0)?;
        }
        while wire.stream().0.len() < PIECE {
            let from = (&self.pushed, Duration::ZERO);
            match hub.push_step(wire, self.seat, from, &mut self.world)? {
                Step::Took => {}
                Step::Quiet => return Ok(true),
                Step::Over => return Ok(false),
            }
        }
        Ok(true)
    }
}

/// The stream ended, however it did: its player has none.
impl Drop for PushFeed {
    fn drop(&mut self) {
        if let Some(hub) = self.hub.upgrade() {
            hub.stop_listening(self.seat.0, &self.pushed);
        }
    }
}

/// Room for the frames of a piece: what is written to it is kept, and there is nothing to read.
struct Room(Vec<u8>);

impl io::Read for Room {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl io::Write for Room {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Duplex for Room {
    fn set_read_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }

    fn set_write_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
}

impl Hub {
    /// `LISTEN <version>`: the push stream of the seat its connection holds. Everything the
    /// server sends this player on its own goes here as soon as it is ready: its orders and the
    /// resources' packets (through `resources::Service::listen`), and the world's clock when the
    /// stream opens and every [`CLOCK_EVERY`]. The stream ends when its seat is freed or taken
    /// back on another connection. Written by the calling thread: for a stream no lane has (a
    /// test's); a game's is [`Hub::feed_listener`]'s.
    pub(crate) fn serve_listen<S: Duplex>(
        &self,
        mut wire: Wire<S>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        let seat = match self.listening_seat(hello, link) {
            Ok(seat) => seat,
            Err(refused) => return wire.write(refused),
        };
        let (send, pushed) = push_channel();
        self.start_listening(seat, send)?;
        let result = self.serve_pushes(&mut wire, seat.0, seat.1, &pushed);
        self.stop_listening(seat.0, &pushed);
        result
    }

    /// [`Hub::serve_listen`] on a game's own stream: its connection's lane writes it from now
    /// on, and the thread that read its first line is done.
    pub(crate) fn feed_listener(
        self: &Arc<Self>,
        mut wire: Wire<Metered<Stream>>,
        hello: &str,
        link: &Link,
    ) -> Result<(), Error> {
        let seat = match self.listening_seat(hello, link) {
            Ok(seat) => seat,
            Err(refused) => return wire.write(refused),
        };
        let (send, pushed) = push_channel();
        // Before the game hears that it listens: nothing decided after that may miss it.
        self.start_listening(seat, send.clone())?;
        let feed = PushFeed {
            hub: Arc::downgrade(self),
            seat,
            pushed,
            world: WorldSent::default(),
            opened: false,
        };
        let stream = romevi_quic::Stream::from(wire.into_inner().into_inner());
        let feeder = stream.feed(Box::new(feed), FRAME_TIMEOUT);
        send.wakes(move || feeder.wake());
        Ok(())
    }

    /// The seat a `LISTEN` is for, or the line that refuses it.
    fn listening_seat(&self, hello: &str, link: &Link) -> Result<(PlayerId, u64), &'static str> {
        let mut fields = hello.split_whitespace().skip(1);
        if fields.next() != Some(VERSION) {
            return Err("ERROR version");
        }
        if fields.next().is_some() {
            return Err("ERROR bad-frame");
        }
        link.seat()
            .filter(|seat| self.listens(*seat))
            .ok_or("ERROR key")
    }

    /// Whether the seat is still held on the connection it was.
    fn listens(&self, (id, connection): (PlayerId, u64)) -> bool {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let seat = lobby.seats.get(&id);
        seat.is_some_and(|seat| seat.connection == connection && seat.left.is_none())
    }

    /// What is sent to the player goes to `send` from now on: the server's orders and the
    /// resources' packets.
    fn start_listening(
        &self,
        (id, connection): (PlayerId, u64),
        send: PushSender,
    ) -> Result<(), Error> {
        if let Ok(mut streams) = self.streams.lock() {
            streams.insert(id, (connection, send.clone()));
        }
        // A new stream's game has no looks yet: it is told them as its views show what they
        // are of.
        self.scope_forget(id);
        match self.resources.get() {
            Some(service) => service.listen(id, connection, send),
            None => Ok(()),
        }
    }

    /// The push stream that `pushed` feeds is over: player `id` has none, unless another took
    /// its place.
    fn stop_listening(&self, id: PlayerId, pushed: &PushReceiver) {
        if let Ok(mut streams) = self.streams.lock()
            && streams
                .get(&id)
                .is_some_and(|(_, sender)| sender.feeds(pushed))
        {
            streams.remove(&id);
            drop(streams);
            self.scope_forget(id);
        }
    }

    /// The push stream of the seat `(id, connection)`: how it opens ([`Hub::open_pushes`]),
    /// then the world's order whenever it is due and everything that comes on `pushed`, until
    /// the seat is no longer this connection's, the channel closes, or the stream fell behind
    /// (too much waits for it: [`fell_behind`]). What belongs to a player or a vehicle the game
    /// may not see (looks, sits, carries, fastenings) comes with its view instead.
    pub(crate) fn serve_pushes<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        id: PlayerId,
        connection: u64,
        pushed: &PushReceiver,
    ) -> Result<(), Error> {
        self.open_pushes(wire, id)?;
        let mut world = WorldSent::default();
        let from = (pushed, push::SEAT_CHECK_EVERY);
        while !matches!(
            self.push_step(wire, (id, connection), from, &mut world)?,
            Step::Over
        ) {}
        Ok(())
    }

    /// How a push stream opens: `LISTENING`, the relationship groups, the texture replacements,
    /// the voice effects, the peds' looks, the player's money, ammunition and condition.
    fn open_pushes<S: Duplex>(&self, wire: &mut Wire<S>, id: PlayerId) -> Result<(), Error> {
        wire.write("LISTENING")?;
        // Also when empty: a stream opened again puts back what the game applied before.
        let groups = self.world(|world| world.relations.order());
        write_orders(wire, [groups])?;
        if let Some(textures) = self.world(|world| world.textures.for_join()) {
            write_orders(wire, [textures])?;
        }
        if let Some(effects) = self.voice_effects_order() {
            write_orders(wire, [effects])?;
        }
        // One write each: every order fits a packet, all of them may not.
        for looks in self.world(|world| world.ped_looks.everyone()) {
            write_orders(wire, [looks])?;
        }
        if let Some(money) = self.money_order(id) {
            write_orders(wire, [money])?;
        }
        if let Some(ammo) = self.ammo_order(id) {
            write_orders(wire, [ammo])?;
        }
        // Whether resources made the player invincible or frozen: kept with the seat.
        if let Some(condition) = self.world(|world| world.condition_order(id)) {
            write_orders(wire, [condition])?;
        }
        Ok(())
    }

    /// One step of a push stream: whether it fell behind; every
    /// [`push::SEAT_CHECK_EVERY`] whether the seat still holds, what the owner set and which items
    /// are open to the player; then the next message, waited for at most as long as given.
    fn push_step<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        seat: (PlayerId, u64),
        (pushed, wait): (&PushReceiver, Duration),
        world: &mut WorldSent,
    ) -> Result<Step, Error> {
        use decisions::Outgoing;
        use std::sync::mpsc::RecvTimeoutError;
        if let Some(behind) = pushed.fell_behind() {
            return Err(fell_behind(seat.0, behind));
        }
        let now = Instant::now();
        let before = world.looked;
        let due = before.is_none_or(|at| now - at >= push::SEAT_CHECK_EVERY);
        if due {
            world.looked = Some(now);
            if before.is_some() && !self.listens(seat) {
                return Ok(Step::Over);
            }
        }
        if due || world.stale {
            self.push_world(wire, seat.0, world)?;
        }
        if due || std::mem::take(&mut world.unlocks_stale) {
            self.push_unlocks(wire, seat.0, &mut world.unlocks)?;
        }
        Ok(match pushed.recv_timeout(wait) {
            Ok(Outgoing::Packets(bytes)) => {
                wire.write_with_bytes(&format!("DATA {}", bytes.len()), &bytes)?;
                Step::Took
            }
            // Sent with the next step, at once.
            Ok(Outgoing::World) => {
                world.stale = true;
                Step::Took
            }
            Ok(Outgoing::Unlocks) => {
                world.unlocks_stale = true;
                Step::Took
            }
            Err(RecvTimeoutError::Timeout) => Step::Quiet,
            Err(RecvTimeoutError::Disconnected) => Step::Over,
        })
    }

    /// The items opened or closed for `id`, when they changed since revision `sent`.
    pub(crate) fn push_unlocks<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        id: PlayerId,
        sent: &mut u64,
    ) -> Result<(), Error> {
        let changed = self.world(|world| {
            let revision = world.item_rules.revision(id);
            (revision != *sent).then(|| (revision, world.item_rules.order(id)))
        });
        if let Some((revision, order)) = changed {
            write_orders(wire, [order])?;
            *sent = revision;
        }
        Ok(())
    }

    /// The world's order and the features' on `id`'s push stream, when they are due: never sent,
    /// [`CLOCK_EVERY`] since the last time, marked stale, or the settings, the features (the
    /// owner's, with what resources set for this player) or the player's place changed. Without a world service nothing is written.
    pub(crate) fn push_world<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        id: PlayerId,
        sent: &mut WorldSent,
    ) -> Result<(), Error> {
        let station = self.radio_station();
        if sent.station.as_ref() != Some(&station) {
            write_orders(wire, [Order::Station(station.clone())])?;
            sent.station = Some(station);
        }
        let settings = self.world_settings();
        let features = self.features_for(id);
        let (place, stamp) = self.place_of(id);
        let now = (settings, features, stamp);
        let due = sent.stale
            || sent.with != Some(now)
            || sent.at.is_none_or(|at| at.elapsed() >= CLOCK_EVERY);
        if !due {
            return Ok(());
        }
        if let Some(world) = self.world_store.get() {
            let wall = crate::app::hub::wall_clock();
            let orders = [world.order_in(settings, &place, wall), features.order(wall)];
            write_orders(wire, orders)?;
        }
        sent.at = Some(Instant::now());
        sent.with = Some(now);
        sent.stale = false;
        Ok(())
    }
}

/// The end of `id`'s push stream when its game fell behind reading it: logged, and an error the
/// stream ends with. Its game opens the stream again and is sent its state anew.
pub(crate) fn fell_behind(id: PlayerId, behind: Behind) -> Error {
    let kib = behind.bytes / KIB;
    warn!(
        "player",
        "player {id}'s game fell too far behind in reading its push stream ({} messages, {kib} KiB waiting); the stream was ended",
        behind.messages
    );
    Error::Io(std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        "the game fell too far behind in reading its push stream",
    ))
}

/// Bytes in a KiB, for the log.
const KIB: usize = 1024;

/// `orders` as one `DATA` frame of the push stream: one packet a line.
fn write_orders<S: Duplex>(
    wire: &mut Wire<S>,
    orders: impl IntoIterator<Item = Order>,
) -> Result<(), Error> {
    let mut bytes = Vec::new();
    for order in orders {
        if !bytes.is_empty() {
            bytes.push(b'\n');
        }
        bytes.extend_from_slice(&ToClient::Order(order).encode()?);
    }
    wire.write_with_bytes(&format!("DATA {}", bytes.len()), &bytes)
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A seat's push stream (`LISTEN`): what the server sends a player on its own.
use crate::{
    app::Hub,
    net::connection::Link,
    resources::service::{Behind, PushReceiver, push_channel},
    world::{self, decisions},
};
use romevi_session::{Duplex, Error, Order, PlayerId, VERSION, Wire, packet::ToClient, push};
use std::time::{Duration, Instant};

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
}

impl Hub {
    /// `LISTEN <version>`: the push stream of the seat its connection holds. Everything the
    /// server sends this player on its own goes here as soon as it is ready: its orders and the
    /// resources' packets (through `resources::Service::listen`), and the world's clock when the
    /// stream opens and every [`CLOCK_EVERY`]. The stream ends when its seat is freed or taken
    /// back on another connection.
    pub(crate) fn serve_listen<S: Duplex>(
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
        let (send, pushed) = push_channel();
        if let Ok(mut streams) = self.streams.lock() {
            streams.insert(id, (connection, send.clone()));
        }
        // A new stream's game has no looks yet: it is told them as its views show what they
        // are of.
        self.scope_forget(id);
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
            self.scope_forget(id);
        }
        result
    }

    /// The push stream of the seat `(id, connection)`: `LISTENING`, the relationship groups, the
    /// texture replacements, the voice effects, the peds' looks, the player's money, ammunition
    /// and condition, then the world's order whenever it is due and everything that comes on `pushed`, until the seat is
    /// no longer this connection's, the channel closes, or the stream fell behind (too much
    /// waits for it: [`fell_behind`]). What belongs to a player or a vehicle
    /// the game may not see (looks, sits, carries, fastenings) comes with its view instead.
    pub(crate) fn serve_pushes<S: Duplex>(
        &self,
        wire: &mut Wire<S>,
        id: PlayerId,
        connection: u64,
        pushed: &PushReceiver,
    ) -> Result<(), Error> {
        use decisions::Outgoing;
        use std::sync::mpsc::RecvTimeoutError;
        wire.write("LISTENING")?;
        if let Some(groups) = self.world(|world| world.relations.order()) {
            write_orders(wire, [groups])?;
        }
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
        let mut world = WorldSent::default();
        // A game that just connected has no rule: only a player who has some is told.
        let mut unlocks = 0;
        loop {
            if let Some(behind) = pushed.fell_behind() {
                return Err(fell_behind(id, behind));
            }
            self.push_world(wire, id, &mut world)?;
            self.push_unlocks(wire, id, &mut unlocks)?;
            match pushed.recv_timeout(push::SEAT_CHECK_EVERY) {
                Ok(Outgoing::Packets(bytes)) => {
                    wire.write_with_bytes(&format!("DATA {}", bytes.len()), &bytes)?;
                }
                // Sent at the top of the loop, at once.
                Ok(Outgoing::World) => world.stale = true,
                Ok(Outgoing::Unlocks) => {}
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

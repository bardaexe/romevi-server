// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Serving a connection: its packets opened, its timer run, its events told to the handles, and
//! what it has to send sealed and sent. Whichever thread has the connection's turn does it, with
//! the connection's lock held.

use std::{sync::Arc, time::Instant};

use quinn_proto::{ConnectionHandle, Dir, Event, StreamEvent};

use crate::connection::Reason;

use super::arrivals::Arrived;
use super::lock;
use super::state::{Entry, Inbox, Shared, Slot, Unsent};

/// How often one connection may be asked for something to send in one turn (each a packet, or
/// several of one size where the system takes them at once): a download waits behind the others.
const SENDS_A_TURN: usize = 32;

/// A thread that serves connections.
pub(super) struct Worker<'a> {
    pub(super) shared: &'a Shared,
    /// The lane it is; none for the socket's thread.
    pub(super) lane: Option<usize>,
    /// Room for the packet being sealed.
    pub(super) buffer: Vec<u8>,
}

/// What sending came to.
enum Sent {
    /// Everything went.
    All,
    /// There may be more.
    More,
    /// The socket has no room: the connection is served again when it has.
    Blocked,
}

impl Worker<'_> {
    /// One whole turn of `slot`, without a handler: what came for it is taken in, and what it
    /// has to send is sent. The connection's turn ends with it.
    pub(super) fn serve(&mut self, slot: &Arc<Slot>) {
        // Whatever is put there from now on brings another turn.
        slot.turn.begin();
        let now = Instant::now();
        let mut guard = slot.entry.lock();
        let (mut more, mut gone) = (false, false);
        if let Some(entry) = guard.as_mut() {
            self.take_in(slot, entry, now);
            let (sent, drained) = self.send_off(slot, entry, now);
            if drained {
                self.forget_timer(slot, entry);
                *guard = None;
                gone = true;
                let ended = Reason::Transport("the connection ended".into());
                let _ = slot.closed.set(ended);
                slot.ready.notify_all();
            } else {
                more = matches!(sent, Sent::More) || !entry.received.is_empty();
            }
        }
        drop(guard);
        #[cfg(feature = "server")]
        if gone {
            slot.drop_feed();
        }
        #[cfg(not(feature = "server"))]
        let _ = gone;
        self.shared.served(slot, more);
    }

    /// The connection was closed and its endpoint ends: what it still has to say is sent now,
    /// whoever's turn it is.
    pub(super) fn last_words(&mut self, slot: &Arc<Slot>) {
        if let Some(entry) = slot.entry.lock().as_mut() {
            self.transmit_all(slot, entry, Instant::now());
        }
    }

    /// Opens the packets that came for the connection, in their order, and runs its timer when
    /// it is due. Where a lane serves it, its datagrams are kept with when each came.
    pub(super) fn take_in(&self, slot: &Slot, entry: &mut Entry, now: Instant) {
        let Inbox { packets, due } = slot.opened();
        for (at, packet) in packets {
            entry.conn.handle_event(packet);
            if self.lane.is_some() {
                let most = self.shared.datagram_receive_buffer;
                while let Some(datagram) = entry.conn.datagrams().recv() {
                    entry.received.keep(at, datagram, most);
                }
            }
        }
        if due || entry.timer.is_some_and(|(at, _)| at <= now) {
            // So that it is kept anew, also when the next one is due at the same time.
            self.forget_timer(slot, entry);
            entry.conn.handle_timeout(now);
        }
    }

    /// Tells the endpoint and the handles what happened, and sends what the connection has to
    /// send; also whether the connection is gone for good.
    fn send_off(&mut self, slot: &Arc<Slot>, entry: &mut Entry, now: Instant) -> (Sent, bool) {
        let (mut drained, mut told, mut sent) = (false, false, Sent::All);
        // Sending may bring events of its own.
        for _ in 0..2 {
            drained |= self.endpoint_events(slot, entry);
            told |= self.events(slot, entry);
            if matches!(sent, Sent::All) {
                sent = self.transmit_all(slot, entry, now);
            }
        }
        if told {
            slot.ready.notify_all();
        }
        if !drained {
            self.keep_timer(slot, entry);
        }
        (sent, drained)
    }

    /// Has the lane keep the connection's timer as it is now.
    fn keep_timer(&self, slot: &Arc<Slot>, entry: &mut Entry) {
        let timer = entry.conn.poll_timeout().map(|at| (at, self.lane));
        if timer == entry.timer {
            return;
        }
        self.forget_timer(slot, entry);
        if let Some((at, lane)) = timer {
            self.shared.lane(lane).set_timer(at, slot);
        }
        entry.timer = timer;
    }

    fn forget_timer(&self, slot: &Slot, entry: &mut Entry) {
        if let Some((at, lane)) = entry.timer.take() {
            self.shared.lane(lane).drop_timer(at, slot);
        }
    }

    /// Sends what the connection has to send, the packet that waited for room first.
    fn transmit_all(&mut self, slot: &Arc<Slot>, entry: &mut Entry, now: Instant) -> Sent {
        if let Some(unsent) = entry.unsent.take()
            && self.shared.send(&unsent.packet()).is_err()
        {
            entry.unsent = Some(unsent);
            return self.wait_for_room(slot);
        }
        let segments = self.shared.link.max_segments();
        for _ in 0..SENDS_A_TURN {
            self.buffer.clear();
            let transmit = entry.conn.poll_transmit(now, segments, &mut self.buffer);
            let Some(transmit) = transmit else {
                return Sent::All;
            };
            let data = &self.buffer[..transmit.size];
            if !self.shared.send_transmit(&transmit, data, entry.connected) {
                entry.unsent = Some(Unsent {
                    data: data.to_vec(),
                    destination: transmit.destination,
                    source: transmit.src_ip,
                    ecn: transmit.ecn.map(|ecn| ecn as u8),
                    segment_size: transmit.segment_size,
                });
                return self.wait_for_room(slot);
            }
        }
        Sent::More
    }

    /// The socket's thread wants the connection again once the socket has room.
    fn wait_for_room(&self, slot: &Arc<Slot>) -> Sent {
        self.shared.blocked.lock().push(Arc::clone(slot));
        if self.lane.is_some() {
            self.shared.wake();
        }
        Sent::Blocked
    }

    /// Hands the connection's endpoint events to the endpoint; true once it is drained, and
    /// forgotten there.
    fn endpoint_events(&self, slot: &Slot, entry: &mut Entry) -> bool {
        let mut drained = false;
        while let Some(event) = entry.conn.poll_endpoint_events() {
            let last = event.is_drained();
            let reply = {
                let mut routing = self.shared.routing.lock();
                let reply = routing
                    .endpoint
                    .handle_event(ConnectionHandle(slot.handle), event);
                if last {
                    routing.forget(slot, entry.connected);
                }
                reply
            };
            if let Some(reply) = reply {
                entry.conn.handle_event(reply);
            }
            drained |= last;
        }
        if drained {
            // `wait_idle` sleeps on the accept condition variable.
            self.shared.accept_ready.notify_all();
        }
        drained
    }

    /// Handles the connection's application events; true if a handle may want to know.
    fn events(&self, slot: &Arc<Slot>, entry: &mut Entry) -> bool {
        let mut told = false;
        while let Some(event) = entry.conn.poll() {
            told = true;
            match event {
                Event::Connected => self.connected(slot, entry),
                Event::ConnectionLost { reason } => {
                    let refused = entry.seen.as_ref().is_some_and(|seen| lock(seen).refused);
                    let _ = slot.closed.set(Reason::from_quic(reason, refused));
                }
                Event::Stream(StreamEvent::Opened { dir }) => self.opened(slot, entry, dir),
                Event::Stream(StreamEvent::Finished { id }) => {
                    entry.acknowledged.insert(id);
                }
                Event::DatagramReceived => self.has_datagrams(slot, entry),
                Event::HandshakeDataReady | Event::Stream(_) | Event::DatagramsUnblocked => {}
            }
        }
        told
    }

    fn connected(&self, slot: &Arc<Slot>, entry: &mut Entry) {
        entry.connected = true;
        if let Some(seen) = &entry.seen
            && let Some(key) = lock(seen).key
        {
            let _ = slot.key.set(key);
        }
        let mut routing = self.shared.routing.lock();
        if !routing.server || routing.closing {
            return;
        }
        if !routing.by_arrival {
            routing.accepted.push_back(Arc::clone(slot));
        } else if slot.came_in {
            let arrived = Arrived::Connected(Arc::clone(slot));
            routing.arrivals.push_back(arrived);
        }
        drop(routing);
        self.shared.accept_ready.notify_all();
    }

    /// The peer opened streams.
    fn opened(&self, slot: &Arc<Slot>, entry: &mut Entry, dir: Dir) {
        while let Some(id) = entry.conn.streams().accept(dir) {
            if dir != Dir::Bi {
                continue;
            }
            // Queued before the routing is asked: whoever turns the arrivals on meanwhile finds
            // it here ([`Routing::take_arrivals`]).
            entry.incoming.push_back(id);
            let mut routing = self.shared.routing.lock();
            if routing.by_arrival && slot.came_in {
                let arrived = Arrived::Stream(Arc::clone(slot));
                routing.arrivals.push_back(arrived);
                drop(routing);
                self.shared.accept_ready.notify_all();
            }
        }
    }

    /// Datagrams came and no lane takes them: [`super::Endpoint::recv_datagram`] may.
    fn has_datagrams(&self, slot: &Arc<Slot>, entry: &mut Entry) {
        if self.lane.is_none() && !entry.queued_datagrams {
            self.shared.queue_datagrams(slot, entry);
        }
    }
}

impl Shared {
    /// The connection was just accepted: datagrams found too early are looked for again now,
    /// since QUIC tells of new ones only while none wait.
    pub(super) fn look_for_datagrams(&self, slot: &Arc<Slot>) {
        if let Some(entry) = slot.entry.lock().as_mut()
            && std::mem::take(&mut entry.early_datagrams)
        {
            self.queue_datagrams(slot, entry);
        }
    }

    /// [`super::Endpoint::recv_datagram`] looks at the connection soon.
    fn queue_datagrams(&self, slot: &Arc<Slot>, entry: &mut Entry) {
        entry.queued_datagrams = true;
        let mut routing = self.routing.lock();
        routing.datagrams.push_back(Arc::clone(slot));
        drop(routing);
        self.datagram_ready.notify_all();
    }
}

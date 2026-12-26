// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Arrivals: a server's one queue of what its connections bring (a connection whose handshake
//! finished, a stream a peer opened, a connection gone), so one thread can take them all and no
//! connection needs a thread of its own waiting in [`Connection::accept_bi`].
//!
//! A server endpoint takes its connections one way or the other: once [`Endpoint::arrival`] is
//! called, connections and streams are no longer queued for [`Endpoint::accept`] and
//! [`Connection::accept_bi`] (those already accepted move over to the arrivals). Only
//! connections that came in arrive: one the server dialled out (to its relay) does not.

use std::{io, sync::Arc, time::Instant};

use crate::{
    connection::{Connection, Reason},
    stream::Stream,
};

use super::Endpoint;
use super::state::{Routing, Slot};

/// What a server's connections brought ([`Endpoint::arrival`]).
#[derive(Debug)]
pub enum Arrival {
    /// A connection whose handshake finished.
    Connected(Connection),
    /// A stream the peer of the connection opened.
    Stream(Connection, Stream),
    /// The connection with this id ([`Connection::id`]) ended and is gone.
    Closed(u64),
}

/// An arrival as the routing queues it. By the connection itself: its handle is given again once
/// it is gone.
pub(super) enum Arrived {
    Connected(Arc<Slot>),
    /// One more stream waits in the connection's queue.
    Stream(Arc<Slot>),
    Closed(u64),
}

impl Endpoint {
    /// The next arrival on a server, waiting until `deadline` (a timed-out error then). Ends
    /// with [`Reason::Stopped`] once the endpoint closes. From the first call on, connections
    /// and streams come only here (see the module's documentation).
    pub fn arrival(&self, deadline: Option<Instant>) -> io::Result<Arrival> {
        let shared = self.shared();
        self.take_arrivals();
        loop {
            let mut routing = shared.routing.lock();
            let arrived = loop {
                if let Some(arrived) = routing.arrivals.pop_front() {
                    break arrived;
                }
                if routing.closing || shared.is_stopped() {
                    return Err(Reason::Stopped.into());
                }
                routing = routing.wait(&shared.accept_ready, deadline)?;
            };
            // Before a connection is looked at: its lock comes first.
            drop(routing);
            if let Some(arrival) = self.hand_out(arrived) {
                return Ok(arrival);
            }
        }
    }

    /// The arrival `arrived` stands for; none when its connection or stream is gone already.
    fn hand_out(&self, arrived: Arrived) -> Option<Arrival> {
        match arrived {
            Arrived::Connected(slot) => {
                slot.entry.lock().as_ref()?;
                let connection = slot.adopt(self);
                self.shared().look_for_datagrams(&slot);
                Some(Arrival::Connected(connection))
            }
            Arrived::Stream(slot) => {
                let id = slot.entry.lock().as_mut()?.incoming.pop_front()?;
                let connection = slot.adopt(self);
                Some(Arrival::Stream(
                    connection.clone(),
                    Stream::new(connection, id),
                ))
            }
            Arrived::Closed(id) => Some(Arrival::Closed(id)),
        }
    }

    /// From now on connections and streams are queued as arrivals; those accepted already, and
    /// the streams they carry, move over.
    fn take_arrivals(&self) {
        let accepted = self.shared().routing.lock().take_arrivals();
        for slot in accepted {
            // A stream that comes between the two locks is queued twice; the second finds
            // nothing left.
            let streams = slot
                .entry
                .lock()
                .as_ref()
                .map_or(0, |entry| entry.incoming.len());
            let mut routing = self.shared().routing.lock();
            for _ in 0..streams {
                let arrived = Arrived::Stream(Arc::clone(&slot));
                routing.arrivals.push_back(arrived);
            }
        }
    }
}

impl Routing {
    /// Turns the arrivals on; the connections that were accepted before (once).
    fn take_arrivals(&mut self) -> Vec<Arc<Slot>> {
        if self.by_arrival {
            return Vec::new();
        }
        self.by_arrival = true;
        let accepted = std::mem::take(&mut self.accepted).into_iter();
        let accepted: Vec<Arc<Slot>> = accepted.filter(|slot| slot.came_in).collect();
        for slot in &accepted {
            let arrived = Arrived::Connected(Arc::clone(slot));
            self.arrivals.push_back(arrived);
        }
        accepted
    }
}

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

use std::{io, time::Instant};

use crate::{
    connection::{Connection, Reason},
    stream::Stream,
};

use super::commands::wait_on;
use super::state::State;
use super::{Endpoint, lock};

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

/// An arrival as the state queues it: by the connection's handle and its id. A handle is given
/// again once its connection is gone, an id never, so what a gone connection left in the queue is
/// not taken for the next one's.
pub(super) enum Arrived {
    Connected(usize, u64),
    Stream(usize, u64),
    Closed(u64),
}

impl Endpoint {
    /// The next arrival on a server, waiting until `deadline` (a timed-out error then). Ends
    /// with [`Reason::Stopped`] once the endpoint closes. From the first call on, connections
    /// and streams come only here (see the module's documentation).
    pub fn arrival(&self, deadline: Option<Instant>) -> io::Result<Arrival> {
        let shared = self.shared();
        let mut state = lock(&shared.state);
        state.take_arrivals();
        loop {
            while let Some(arrived) = state.arrivals.pop_front() {
                if let Some(arrival) = self.hand_out(&mut state, arrived) {
                    return Ok(arrival);
                }
            }
            if state.closing || state.stopped {
                return Err(Reason::Stopped.into());
            }
            state = wait_on(&shared.accept_ready, state, deadline)?;
        }
    }

    /// The arrival `arrived` stands for; none when its connection or stream is gone already.
    fn hand_out(&self, state: &mut State, arrived: Arrived) -> Option<Arrival> {
        let of = |entry: &&mut super::state::Entry, connection| entry.slot.id == connection;
        match arrived {
            Arrived::Connected(handle, connection) => {
                state
                    .entries
                    .get_mut(&handle)
                    .filter(|entry| of(entry, connection))?;
                self.adopt(state, handle).map(Arrival::Connected)
            }
            Arrived::Stream(handle, connection) => {
                let entry = state
                    .entries
                    .get_mut(&handle)
                    .filter(|entry| of(entry, connection))?;
                let id = entry.incoming.pop_front()?;
                let connection = self.adopt(state, handle)?;
                Some(Arrival::Stream(
                    connection.clone(),
                    Stream::new(connection, id),
                ))
            }
            Arrived::Closed(id) => Some(Arrival::Closed(id)),
        }
    }
}

impl State {
    /// From now on connections and streams are queued as arrivals; those accepted already, and
    /// the streams they carry, move over.
    fn take_arrivals(&mut self) {
        if self.by_arrival {
            return;
        }
        self.by_arrival = true;
        for handle in std::mem::take(&mut self.accepted) {
            let Some(entry) = self.entries.get(&handle).filter(|entry| entry.came_in()) else {
                continue;
            };
            let (id, streams) = (entry.slot.id, entry.incoming.len());
            self.arrivals.push_back(Arrived::Connected(handle, id));
            for _ in 0..streams {
                self.arrivals.push_back(Arrived::Stream(handle, id));
            }
        }
    }
}

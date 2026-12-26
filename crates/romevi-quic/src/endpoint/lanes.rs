// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Lanes: a server's threads that serve the connections that came in, each lane its own. A lane
//! opens what came for a few of its connections, hands the datagrams among it to the server's
//! handler, and then seals and sends what the connections have to send, the answers included.
//! What holds for a connection whatever the lanes do is in `docs/design/TRANSPORT.md`.
//!
//! A lane sleeps until one of its connections is wanted or a timer of theirs is due; one that
//! serves none is never woken. As many lanes work as the connections need, and share them
//! evenly ([`super::balance`]); whichever lane finds that due evens them out, so a server on which
//! nothing happens wakes nobody.

use std::{
    io,
    panic::{self, AssertUnwindSafe},
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

use bytes::Bytes;

use crate::connection::Connection;

use super::Endpoint;
use super::balance::{BALANCE_EVERY, Balance, LaneLoad};
use super::drive::Worker;
use super::lane::Lane;
use super::order::{Ordered, Rank, holds_nothing};
use super::state::{Routing, Shared, Slot};

/// The connections one turn of a lane serves, and the datagrams it takes of each: what is left
/// waits behind the lane's other connections, so nobody's flood holds the others up.
const CONNECTIONS_A_TURN: usize = 8;
const DATAGRAMS_A_CONNECTION: usize = 8;

/// A datagram as a lane hands it to the server.
#[derive(Clone, Debug)]
pub struct Datagram {
    /// The connection it came on.
    pub connection: Connection,
    /// When its packet was read from the socket, however long it waited since.
    pub at: Instant,
    /// What it carries.
    pub bytes: Bytes,
}

/// The lanes of an endpoint.
pub(crate) struct Lanes {
    lanes: Vec<Lane>,
    /// When the loads were last looked at, and what was made of them.
    balance: Ordered<(Instant, Balance)>,
}

impl Lanes {
    pub(super) fn lane(&self, index: usize) -> Option<&Lane> {
        self.lanes.get(index)
    }
}

impl Endpoint {
    /// Starts `count` threads (at least one) named `<name>-<number>` that serve every connection
    /// that comes in: open and seal its packets, and hand the datagrams it sends to
    /// `handler(number)`'s handler, a few connections' at a time, those of one connection in
    /// the order they came and never two threads at once. What the handler sends goes out as
    /// soon as it returns. The threads end with the endpoint. From then on
    /// [`Endpoint::recv_datagram`] and [`Connection::recv_datagram`] get nothing. Once only,
    /// before connections are taken.
    pub fn serve_datagrams<H>(
        &self,
        (count, name): (usize, &str),
        mut handler: impl FnMut(usize) -> H,
    ) -> io::Result<()>
    where
        H: FnMut(&[Datagram]) + Send + 'static,
    {
        let shared = self.shared();
        let count = count.max(1);
        let lanes = Lanes {
            lanes: (0..count).map(|_| Lane::default()).collect(),
            balance: Ordered::new(Rank::Small, (Instant::now(), Balance::default())),
        };
        if shared.lanes.set(lanes).is_err() {
            return Err(io::Error::other("the datagrams are served already"));
        }
        for index in 0..count {
            let (shared, mut handler) = (Arc::clone(shared), handler(index));
            std::thread::Builder::new()
                .name(format!("{name}-{index}"))
                .spawn(move || {
                    let mut worker = Worker::new(&shared, Some(index));
                    while worker.turn(index, &mut handler) {}
                })?;
        }
        Ok(())
    }

    /// What each lane serves and how busy it is.
    pub fn lanes(&self) -> Vec<LaneLoad> {
        let shared = self.shared();
        let routing = shared.routing.lock();
        shared.loads(&routing, Instant::now())
    }
}

impl Worker<'_> {
    /// One turn of lane `index`: sleeps until a connection of its own is wanted, opens what came
    /// for the next few, hands their datagrams to `handler`, sends, and looks whether the lanes'
    /// loads are to be evened out. False once the endpoint stopped.
    fn turn(&mut self, index: usize, handler: &mut impl FnMut(&[Datagram])) -> bool {
        let shared = self.shared;
        let lane = shared.lane(Some(index));
        if !shared.wait_for_work(lane) {
            return false;
        }
        let began = Instant::now();
        let (mut turn, mut handed) = (Vec::new(), Vec::new());
        for _ in 0..CONNECTIONS_A_TURN {
            let Some(slot) = lane.next() else {
                break;
            };
            if self.open(&slot, &mut turn) {
                handed.push(slot);
            } else {
                self.feed(&slot);
                self.serve(&slot);
            }
        }
        if !turn.is_empty() {
            lane.waited(
                turn.iter()
                    .map(|datagram| began - datagram.at.min(began))
                    .max(),
            );
            holds_nothing();
            // A handler that panicked said so already. Its lane goes on: the others of its
            // connections must not stop with it.
            let _ = panic::catch_unwind(AssertUnwindSafe(|| handler(&turn)));
            // The last handle of a connection may go here.
            turn.clear();
        }
        for slot in handed {
            self.feed(&slot);
            self.serve(&slot);
        }
        shared.balance();
        lane.work.worked(began, Instant::now());
        true
    }

    /// Opens what came for `slot`, whose turn begins, and puts the datagrams that are the
    /// handler's into `turn`; whether there were any. What it has to send is not sent yet, so
    /// that the answers go with it.
    fn open(&mut self, slot: &Arc<Slot>, turn: &mut Vec<Datagram>) -> bool {
        // Taken before the connection's lock and let go after it: it may be the last.
        let owner = slot.owned();
        slot.turn.begin();
        let before = turn.len();
        let mut guard = slot.entry.lock();
        if let Some(entry) = guard.as_mut() {
            self.take_in(slot, entry, Instant::now());
            for _ in 0..DATAGRAMS_A_CONNECTION {
                let Some((at, bytes)) = entry.received.take() else {
                    break;
                };
                // One the application has not taken yet has no seat: what it sent is for
                // nobody.
                if let Some(connection) = owner.clone() {
                    turn.push(Datagram {
                        connection,
                        at,
                        bytes,
                    });
                }
            }
        }
        drop(guard);
        turn.len() > before
    }
}

impl Shared {
    /// Sleeps until a connection waits for `lane`, waking for its timers; false once the
    /// endpoint stopped.
    fn wait_for_work(&self, lane: &Lane) -> bool {
        loop {
            self.fire(lane, Instant::now());
            // Only this thread adds to its timers: nothing earlier comes while it sleeps.
            let next = lane.deadline();
            let waiting = lane.waiting.lock();
            if self.is_stopped() {
                return false;
            }
            if !waiting.is_empty() {
                return true;
            }
            drop(waiting.sleep(&lane.ready, next));
        }
    }

    /// Wakes every lane: the endpoint stopped.
    pub(super) fn wake_every_lane(&self) {
        if let Some(lanes) = self.lanes.get() {
            for lane in &lanes.lanes {
                // With the queue's lock, so that no lane is between looking and sleeping.
                let waiting = lane.waiting.lock();
                lane.ready.notify_all();
                drop(waiting);
            }
        }
    }

    /// What each lane serves and how busy it was lately.
    fn loads(&self, routing: &Routing, now: Instant) -> Vec<LaneLoad> {
        let Some(lanes) = self.lanes.get() else {
            return Vec::new();
        };
        let mut loads: Vec<LaneLoad> = lanes
            .lanes
            .iter()
            .map(|lane| LaneLoad {
                connections: 0,
                share: lane.work.share(now),
                longest_wait: lane.longest_wait(),
            })
            .collect();
        for routed in routing.connections.values() {
            if let Some(index) = self.lane_of(&routed.slot)
                && let Some(load) = loads.get_mut(index)
            {
                load.connections += 1;
            }
        }
        loads
    }

    /// Evens the lanes' loads out, at most once per [`BALANCE_EVERY`]. A connection goes to its
    /// new lane with its next turn: wherever it waits now it is served there, once.
    fn balance(&self) {
        let Some(lanes) = self.lanes.get() else {
            return;
        };
        let now = Instant::now();
        {
            let mut balance = lanes.balance.lock();
            if now.saturating_duration_since(balance.0) < BALANCE_EVERY {
                return;
            }
            balance.0 = now;
        }
        let mut routing = self.routing.lock();
        let loads = self.loads(&routing, now);
        for lane in &lanes.lanes {
            lane.forget_waits();
        }
        let (moves, first) = {
            let mut balance = lanes.balance.lock();
            (balance.1.look(&loads), balance.1.lane_for_new(&loads))
        };
        routing.first_lane = first;
        for step in moves {
            let slots = routing.connections.values().map(|routed| &routed.slot);
            let from = slots.filter(|slot| self.lane_of(slot) == Some(step.from));
            for slot in from.take(step.connections) {
                slot.lane.store(step.to, Ordering::Release);
            }
        }
    }
}

#[cfg(test)]
mod tests;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Lanes: a server's threads that take what its connections send as datagrams, each lane those
//! of its own connections. A connection is worked on by one lane at a time ([`Turn`]), so what
//! it sent is handed on in the order it came; between two connections there is no order.
//!
//! A lane sleeps until one of its connections has something; one that serves none is never
//! woken. Connections fill the lanes from the lowest and are moved when a lane is overloaded or
//! can be emptied ([`super::balance`]); whichever lane finds that due does it, so a server on
//! which nothing happens wakes nobody.

use std::{
    collections::VecDeque,
    io,
    panic::{self, AssertUnwindSafe},
    sync::{
        Arc, Condvar,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use bytes::Bytes;

use crate::{connection::Connection, meter::Meter};

use super::balance::{BALANCE_EVERY, Balance, LaneLoad};
use super::state::{Shared, State};
use super::turn::Turn;
use super::{Endpoint, lock};

/// The connections one turn of a lane serves, and the datagrams it takes of each: what is left
/// waits behind the lane's other connections, so nobody's flood holds the others up.
const CONNECTIONS_A_TURN: usize = 8;
const DATAGRAMS_A_CONNECTION: usize = 8;

/// A datagram as a lane hands it to the server.
#[derive(Clone, Debug)]
pub struct Datagram {
    /// The connection it came on.
    pub connection: Connection,
    /// When it was read from the socket, however long it waited since.
    pub at: Instant,
    /// What it carries.
    pub bytes: Bytes,
}

/// A connection as the lanes name it: its handle and its id. A handle is given again once its
/// connection is gone, an id never, so what a gone connection left behind is nobody else's.
type Named = (usize, u64);

/// The connections that wait for a lane, the longest first.
pub(super) type Queue = VecDeque<Named>;

/// A connection's place on the lanes.
#[derive(Debug, Default)]
pub(super) struct Served {
    /// The lane it goes to next.
    pub(super) lane: usize,
    turn: Turn,
    /// The datagrams that came and were not taken, with when each did.
    waiting: VecDeque<(Instant, Bytes)>,
    /// Their bytes together.
    bytes: usize,
}

impl Served {
    /// Keeps a datagram that came at `now`. Past `most` bytes the oldest are dropped: what a
    /// game said longest ago matters least.
    fn keep(&mut self, now: Instant, datagram: Bytes, most: usize) {
        self.bytes += datagram.len();
        self.waiting.push_back((now, datagram));
        while self.bytes > most {
            let Some((_, oldest)) = self.waiting.pop_front() else {
                return;
            };
            self.bytes -= oldest.len();
        }
    }

    fn take(&mut self) -> Option<(Instant, Bytes)> {
        let (at, datagram) = self.waiting.pop_front()?;
        self.bytes -= datagram.len();
        Some((at, datagram))
    }
}

/// What a lane needs outside the endpoint's state.
struct Lane {
    ready: Condvar,
    work: Meter,
    /// The longest a datagram waited for it lately, in nanoseconds.
    longest_wait: AtomicU64,
}

/// The lanes of an endpoint.
pub(crate) struct Lanes {
    lanes: Vec<Lane>,
    /// When the loads were last looked at, and what was made of them.
    balance: std::sync::Mutex<(Instant, Balance)>,
}

impl Endpoint {
    /// Starts `count` threads (at least one) named `<name>-<number>` that take the datagrams of
    /// every connection that came in: each turn of one hands `handler(number)`'s handler the
    /// datagrams of a few of its connections, those of one connection in the order they came and
    /// never two threads at once. The threads end with the endpoint. From then on
    /// [`Endpoint::recv_datagram`] and [`Connection::recv_datagram`] get nothing. Once only.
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
        let lanes = (0..count).map(|_| Lane {
            ready: Condvar::new(),
            work: Meter::default(),
            longest_wait: AtomicU64::new(0),
        });
        let lanes = Lanes {
            lanes: lanes.collect(),
            balance: std::sync::Mutex::new((Instant::now(), Balance::default())),
        };
        if shared.lanes.set(lanes).is_err() {
            return Err(io::Error::other("the datagrams are served already"));
        }
        lock(&shared.state).lanes = vec![Queue::new(); count];
        for index in 0..count {
            let (shared, mut handler) = (Arc::clone(shared), handler(index));
            std::thread::Builder::new()
                .name(format!("{name}-{index}"))
                .spawn(move || while shared.lane_turn(index, &mut handler) {})?;
        }
        Ok(())
    }

    /// What each lane serves and how busy it is.
    pub fn lanes(&self) -> Vec<LaneLoad> {
        let shared = self.shared();
        shared.loads(&lock(&shared.state), Instant::now())
    }
}

impl State {
    /// The datagrams connection `handle` has received by `now` go to its lane; nothing while no
    /// lanes are served.
    pub(super) fn to_lane(&mut self, handle: usize, now: Instant) {
        if self.lanes.is_empty() {
            return;
        }
        let most = self.config.datagram_receive_buffer;
        let Some(entry) = self.entries.get_mut(&handle) else {
            return;
        };
        let before = entry.served.waiting.len();
        while let Some(datagram) = entry.conn.datagrams().recv() {
            entry.served.keep(now, datagram, most);
        }
        if entry.served.waiting.len() > before && entry.served.turn.wanted() {
            self.lanes[entry.served.lane].push_back((handle, entry.slot.id));
        }
    }

    /// The entry of the connection `(handle, id)`, unless it is gone.
    fn named(&mut self, (handle, id): Named) -> Option<&mut super::state::Entry> {
        let entry = self.entries.get_mut(&handle);
        entry.filter(|entry| entry.slot.id == id)
    }

    /// The next connections of lane `index` begin their turn: what they have goes into `turn`,
    /// and which they are into `served`.
    fn begin_turn(&mut self, index: usize, turn: &mut Vec<Datagram>, served: &mut Vec<Named>) {
        for _ in 0..CONNECTIONS_A_TURN {
            let Some(named) = self.lanes[index].pop_front() else {
                return;
            };
            let Some(entry) = self.named(named) else {
                continue;
            };
            entry.served.turn.begin();
            served.push(named);
            // One the application has not taken yet has no seat: what it sent is for nobody.
            let owner = entry.handle.upgrade().map(Connection);
            for _ in 0..DATAGRAMS_A_CONNECTION {
                let Some((at, bytes)) = entry.served.take() else {
                    break;
                };
                if let Some(connection) = owner.clone() {
                    turn.push(Datagram {
                        connection,
                        at,
                        bytes,
                    });
                }
            }
        }
    }

    /// The turn of `served` ends: whoever has more waits again, behind the others.
    fn end_turn(&mut self, served: &mut Vec<Named>) {
        for named in served.drain(..) {
            let Some(entry) = self.named(named) else {
                continue;
            };
            let more = !entry.served.waiting.is_empty();
            if entry.served.turn.finish(more) {
                let lane = entry.served.lane;
                self.lanes[lane].push_back(named);
            }
        }
    }
}

impl Shared {
    /// One turn of lane `index`: sleeps until a connection of its own has something, hands it to
    /// `handler`, and looks whether the lanes' loads are to be evened out. False once the
    /// endpoint stopped.
    fn lane_turn(&self, index: usize, handler: &mut impl FnMut(&[Datagram])) -> bool {
        let Some(lane) = self.lanes.get().and_then(|lanes| lanes.lanes.get(index)) else {
            return false;
        };
        let (mut turn, mut served) = (Vec::new(), Vec::new());
        let mut state = lock(&self.state);
        while state.lanes[index].is_empty() {
            if state.stopped {
                return false;
            }
            state = lane
                .ready
                .wait(state)
                .unwrap_or_else(|poison| poison.into_inner());
        }
        let began = Instant::now();
        state.begin_turn(index, &mut turn, &mut served);
        drop(state);
        let waits = turn.iter().map(|datagram| began - datagram.at.min(began));
        if let Some(longest) = waits.max() {
            let nanos = u64::try_from(longest.as_nanos()).unwrap_or(u64::MAX);
            lane.longest_wait.fetch_max(nanos, Ordering::Relaxed);
            // A handler that panicked said so already. Its lane goes on: the others of its
            // connections must not stop with it.
            let _ = panic::catch_unwind(AssertUnwindSafe(|| handler(&turn)));
            // The last handle of a connection may go here: never under the state's lock.
            turn.clear();
        }
        let mut state = lock(&self.state);
        state.end_turn(&mut served);
        self.balance(&mut state);
        // A connection that was moved meanwhile waits for another lane.
        self.wake_lanes(&mut state);
        drop(state);
        lane.work.worked(began, Instant::now());
        true
    }

    /// Wakes the lanes something waits for. A lane at work is not asleep and hears nothing.
    pub(super) fn wake_lanes(&self, state: &mut State) {
        if let Some(lanes) = self.lanes.get() {
            for (lane, queue) in lanes.lanes.iter().zip(&state.lanes) {
                if !queue.is_empty() {
                    lane.ready.notify_one();
                }
            }
        }
    }

    /// Wakes every lane: the endpoint stopped.
    pub(super) fn wake_every_lane(&self) {
        // Taken once so no lane is between looking whether it stopped and sleeping.
        drop(lock(&self.state));
        if let Some(lanes) = self.lanes.get() {
            lanes.lanes.iter().for_each(|lane| lane.ready.notify_all());
        }
    }

    /// What each lane serves and how busy it was lately.
    fn loads(&self, state: &State, now: Instant) -> Vec<LaneLoad> {
        let Some(lanes) = self.lanes.get() else {
            return Vec::new();
        };
        let mut loads: Vec<LaneLoad> = lanes
            .lanes
            .iter()
            .map(|lane| LaneLoad {
                connections: 0,
                share: lane.work.share(now),
                longest_wait: Duration::from_nanos(lane.longest_wait.load(Ordering::Relaxed)),
            })
            .collect();
        for entry in state.entries.values().filter(|entry| entry.came_in()) {
            if let Some(load) = loads.get_mut(entry.served.lane) {
                load.connections += 1;
            }
        }
        loads
    }

    /// Evens the lanes' loads out, at most once per [`BALANCE_EVERY`]. A connection goes to its
    /// new lane with its next turn: wherever it waits now it is served there, once.
    fn balance(&self, state: &mut State) {
        let Some(lanes) = self.lanes.get() else {
            return;
        };
        let now = Instant::now();
        let mut balance = lock(&lanes.balance);
        if now.saturating_duration_since(balance.0) < BALANCE_EVERY {
            return;
        }
        balance.0 = now;
        let loads = self.loads(state, now);
        for lane in &lanes.lanes {
            lane.longest_wait.store(0, Ordering::Relaxed);
        }
        let moves = balance.1.look(&loads);
        state.first_lane = balance.1.lane_for_new(&loads);
        for step in moves {
            let from = state
                .entries
                .values_mut()
                .filter(|entry| entry.came_in() && entry.served.lane == step.from);
            for entry in from.take(step.connections) {
                entry.served.lane = step.to;
            }
        }
    }
}

#[cfg(test)]
mod tests;

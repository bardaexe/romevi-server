// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The endpoint: one thread for the socket and, on a server, lanes that serve the connections
//! ([`lanes`]). Application threads change a connection's buffers under that connection's lock
//! and say it is wanted; whoever serves it sends. Who holds what when is written down in
//! `docs/design/TRANSPORT.md` and checked by [`order`]. No application code is called and no
//! last handle of a connection is dropped while one of the endpoint's locks is held.

use std::{
    fmt, io,
    sync::{Arc, Mutex, MutexGuard},
    thread::JoinHandle,
    time::Duration,
};

use mio::Token;

mod accept;
mod address;
mod arrivals;
#[cfg(feature = "server")]
mod balance;
mod beside;
mod commands;
mod drive;
#[cfg(feature = "server")]
mod feed;
mod lane;
#[cfg(feature = "server")]
mod lanes;
mod order;
#[cfg(feature = "server")]
mod outer;
mod per_ip;
mod socket;
mod start;
mod state;
#[cfg(feature = "server")]
mod tunnel;
mod turn;

pub use arrivals::Arrival;
#[cfg(feature = "server")]
pub use balance::LaneLoad;
#[cfg(feature = "server")]
pub use feed::{Feed, Feeder};
#[cfg(feature = "server")]
pub use lanes::Datagram;
pub(crate) use state::Slot;
use state::{Command, Shared};

const LINK: Token = Token(0);
const WAKE: Token = Token(1);

/// Datagrams read per pass before the connections are driven.
const RECEIVE_BATCH: usize = 64;
/// Datagrams of the largest size the transmit buffer has room for before it grows.
const TRANSMIT_DATAGRAMS: usize = 10;
/// Readiness events one poll takes.
const POLL_EVENTS: usize = 64;

/// Batches read per pass.
const RECEIVE_PASSES: usize = 4;

/// How soon a send that would block is tried again, writable event or not.
const BLOCKED_RETRY: Duration = Duration::from_millis(2);

/// Datagrams beside QUIC kept until read; the oldest are dropped past it.
const BESIDE_KEPT: usize = 32;
/// The largest datagram beside QUIC kept: a STUN answer is far smaller.
const BESIDE_LARGEST: usize = 548;

/// A client rebinds its socket at most this often after network errors.
const REBIND_GAP: Duration = Duration::from_secs(1);

/// A QUIC endpoint (server or client). Clones share it; connections keep it alive. The I/O
/// thread stops when the last clone and the last connection are gone.
#[derive(Clone)]
pub struct Endpoint(Arc<Owner>);

struct Owner {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.shared.command(Command::Stop);
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("local", &self.local_addr().ok())
            .finish()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn deadline_passed() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "deadline passed")
}

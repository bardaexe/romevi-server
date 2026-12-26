// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! An endpoint: one UDP socket, one `quinn_proto::Endpoint` with all its connections behind one
//! mutex, and one std I/O thread (`romevi-quic`) that drives them.
//!
//! The I/O thread waits in `mio` until a packet arrives, a QUIC timer is due or an application
//! thread wakes it; then it reads every datagram, runs the timers, sends what the connections
//! have to send and notifies the waiting handles. Application threads take the mutex briefly,
//! change quinn's buffers and wake the I/O thread. No application lock is ever taken while the
//! endpoint's mutex is held: handles release their connection through a separate command list.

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
mod lanes;
#[cfg(feature = "server")]
mod outer;
mod per_ip;
mod socket;
mod start;
mod state;
#[cfg(feature = "server")]
mod tunnel;
#[cfg(feature = "server")]
mod turn;

pub use arrivals::Arrival;
#[cfg(feature = "server")]
pub use balance::LaneLoad;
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

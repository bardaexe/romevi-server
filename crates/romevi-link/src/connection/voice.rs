// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `VOICE` lane of the connection, for a voice worker on a thread of its own: frames go out
//! at once on the connection the seat holds now, and frames of others reach the worker as they
//! arrive. Whoever reads a datagram routes it: the voice worker's wait ([`VoiceLane::wait`])
//! keeps the datagrams of other lanes it read for the game's own thread, and that thread's
//! reads (`Connection::receive`) keep the voice lane's frames for the worker.
use super::Connection;
use romevi_quic::Reason;
use romevi_session::datagram::voice;
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Frames of others kept until taken; one more pushes out the oldest (two seconds of four
/// speakers).
const MAX_WAITING: usize = 200;
/// Datagrams of other lanes a voice worker read, kept for the game's thread; one more pushes out
/// the oldest. Between two of the game's syncs come at most a view's nine parts and the body
/// poses due with it, one datagram each; this holds several syncs' worth while the game's thread
/// is held up.
pub(crate) const MAX_OTHERS: usize = 256;

/// How often a waiting voice worker looks whether the game's thread read a frame of the lane: a
/// quarter of a frame's length.
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// What the voice lane and the game's thread share.
#[derive(Default)]
pub(crate) struct Shared {
    /// The connection the seat holds now (another after a resume); none before the seat.
    quic: Mutex<Option<romevi_quic::Connection>>,
    waiting: Mutex<VecDeque<Vec<u8>>>,
    /// Datagrams of other lanes a voice worker read, with when each arrived, oldest first.
    others: Mutex<VecDeque<(Instant, Vec<u8>)>>,
    /// A voice worker waits on this connection: the game's thread does not wait long on it.
    pumped: AtomicBool,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub(super) fn connected(&self, quic: &romevi_quic::Connection) {
        *locked(&self.quic) = Some(quic.clone());
    }

    /// A datagram of the lane arrived.
    pub(crate) fn arrived(&self, bytes: Vec<u8>) {
        let mut waiting = locked(&self.waiting);
        if waiting.len() >= MAX_WAITING {
            waiting.pop_front();
        }
        waiting.push_back(bytes);
    }

    /// A datagram of another lane that a voice worker read, arrived at `at`.
    pub(crate) fn other(&self, at: Instant, bytes: Vec<u8>) {
        let mut others = locked(&self.others);
        if others.len() >= MAX_OTHERS {
            others.pop_front();
        }
        others.push_back((at, bytes));
    }

    /// The datagrams of other lanes a voice worker read, oldest first.
    pub(crate) fn take_others(&self) -> Vec<(Instant, Vec<u8>)> {
        locked(&self.others).drain(..).collect()
    }

    /// Whether a voice worker waits on this connection.
    pub(super) fn pumped(&self) -> bool {
        self.pumped.load(Ordering::Acquire)
    }

    /// A datagram read from QUIC by the voice worker, routed: the lane's are collected into
    /// `voice`, the others kept for the game's thread.
    fn route(&self, bytes: &[u8], voice: &mut Vec<Vec<u8>>) {
        if voice::is_voice(bytes) {
            voice.push(bytes.to_vec());
        } else {
            self.other(Instant::now(), bytes.to_vec());
        }
    }
}

/// The voice lane of a [`Connection`], to send and take its datagrams from any thread.
#[derive(Clone)]
pub struct VoiceLane {
    shared: Arc<Shared>,
}

impl VoiceLane {
    /// Sends one datagram of the lane, as `romevi_session::datagram::voice::speak` makes it.
    pub fn send(&self, datagram: &[u8]) -> io::Result<()> {
        if !voice::is_voice(datagram) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not voice"));
        }
        self.quic()?.send_datagram(datagram)
    }

    fn quic(&self) -> io::Result<romevi_quic::Connection> {
        locked(&self.shared.quic)
            .clone()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))
    }

    /// The datagrams of the lane that came since the last call, oldest first, without waiting
    /// (a test's call; a voice worker calls [`VoiceLane::wait`]).
    pub fn take(&self) -> Vec<Vec<u8>> {
        locked(&self.shared.waiting).drain(..).collect()
    }

    /// The lane's datagrams, oldest first: those the game's thread already read, or else the
    /// first to arrive before `deadline` with those right behind it, whichever thread reads
    /// them. Empty when none came in time. A datagram of another lane read meanwhile is kept for the game's thread. A
    /// connection that closed is an error: after a resume, the next call waits on the new one.
    pub fn wait(&self, deadline: Instant) -> io::Result<Vec<Vec<u8>>> {
        let waiting = self.take();
        if !waiting.is_empty() {
            return Ok(waiting);
        }
        // Cloned out of the lock: no lock is held across QUIC.
        let quic = self.quic()?;
        self.shared.pumped.store(true, Ordering::Release);
        loop {
            let until = deadline.min(Instant::now() + LOOK_AGAIN);
            let read = match quic.recv_datagram(Some(until)) {
                Ok(bytes) => Some(bytes),
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut && Reason::of(&error).is_none() =>
                {
                    None
                }
                Err(error) => return Err(error),
            };
            // What the game's thread read meanwhile came before it.
            let mut voice = self.take();
            if let Some(bytes) = &read {
                self.shared.route(bytes, &mut voice);
            }
            if voice.is_empty() {
                if read.is_none() && Instant::now() >= deadline {
                    return Ok(voice);
                }
                continue;
            }
            while let Some(bytes) = quic.try_recv_datagram()? {
                self.shared.route(&bytes, &mut voice);
            }
            return Ok(voice);
        }
    }
}

impl Connection {
    /// The connection's voice lane. Frames of others reach it as they arrive, whichever thread
    /// reads them.
    pub fn voice_lane(&self) -> VoiceLane {
        VoiceLane {
            shared: Arc::clone(&self.voice),
        }
    }
}

/// A lane over `quic` alone, with no seat, and what it shares: the lane's tests.
#[cfg(test)]
pub(crate) fn lane_over(quic: &romevi_quic::Connection) -> (Arc<Shared>, VoiceLane) {
    let shared = Arc::new(Shared::default());
    shared.connected(quic);
    let lane = VoiceLane {
        shared: Arc::clone(&shared),
    };
    (shared, lane)
}

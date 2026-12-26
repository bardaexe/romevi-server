// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bytes the server sent and received, by what they carried ([`Lane`]), for `status`.
//!
//! Counted where they go out and come in: a stream's bytes in its [`Metered`] wrapper, by the
//! lane its first line named; the views' datagrams where a lane sends them, split into the
//! players' part and the entities' part where the view is made; the body poses where a lane
//! takes and passes them on; speech where it comes in and where it is handed on.
//! Each count is one relaxed atomic add: nothing waits for it.
use std::{
    io::{self, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::Duration,
};

use romevi_session::Duplex;

/// What a byte carried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Lane {
    /// The views' header and other players' entries (and the views' datagram headers); in: the
    /// games' syncs.
    Players,
    /// The views' entity entries.
    Entities,
    /// Players' body poses: in, each game's own; out, the others' passed on.
    BodyPoses,
    /// The push stream: the server's orders, the resources' events, the pages' messages.
    Pushes,
    /// The control stream: joining, taking a seat back, the games' requests and their answers.
    Session,
    /// The files stream: resources' pages and files.
    Files,
    /// Proximity voice: the `VOICE` datagrams in and the frames handed on out.
    Voice,
    /// The launchers' leases.
    Launcher,
    /// Looks at the server: its public facts, the roster for tools, account sign-in.
    Lookups,
}

/// Every lane, in the order `status` names them.
pub(crate) const LANES: [Lane; 9] = [
    Lane::Players,
    Lane::Entities,
    Lane::BodyPoses,
    Lane::Pushes,
    Lane::Session,
    Lane::Files,
    Lane::Voice,
    Lane::Launcher,
    Lane::Lookups,
];

impl Lane {
    /// The lane's name in `status`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Lane::Players => "players",
            Lane::Entities => "entities",
            Lane::BodyPoses => "body_poses",
            Lane::Pushes => "pushes",
            Lane::Session => "session",
            Lane::Files => "files",
            Lane::Voice => "voice",
            Lane::Launcher => "launcher",
            Lane::Lookups => "lookups",
        }
    }

    /// The lane of a stream whose first line is `hello` (`crate::app::Hub::serve_stream`).
    pub(crate) fn of_hello(hello: &str) -> Lane {
        match hello.split_whitespace().next() {
            Some("LISTEN") => Lane::Pushes,
            Some("FILES") => Lane::Files,
            Some("LAUNCHER") => Lane::Launcher,
            Some("PUBLIC" | "INSPECT" | "AUTH") => Lane::Lookups,
            _ => Lane::Session,
        }
    }

    fn from_index(index: u8) -> Lane {
        LANES
            .get(usize::from(index))
            .copied()
            .unwrap_or(Lane::Session)
    }
}

/// The bytes each lane sent and received since the server started, and the still players'
/// poses views held back ([`crate::world::motion::IdlePose`]).
#[derive(Default)]
pub(crate) struct Traffic {
    sent: [AtomicU64; LANES.len()],
    received: [AtomicU64; LANES.len()],
    held: AtomicU64,
}

/// One lane's count: what it sent and received.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Counted {
    pub(crate) lane: Lane,
    pub(crate) sent: u64,
    pub(crate) received: u64,
}

impl Traffic {
    pub(crate) fn sent(&self, lane: Lane, bytes: usize) {
        self.sent[lane as usize].fetch_add(bytes as u64, Ordering::Relaxed);
    }

    pub(crate) fn received(&self, lane: Lane, bytes: usize) {
        self.received[lane as usize].fetch_add(bytes as u64, Ordering::Relaxed);
    }

    /// A view showed `count` still players as they were shown before.
    pub(crate) fn held(&self, count: usize) {
        if count > 0 {
            self.held.fetch_add(count as u64, Ordering::Relaxed);
        }
    }

    /// Every lane's count, in [`LANES`]' order.
    pub(crate) fn read(&self) -> Vec<Counted> {
        LANES
            .iter()
            .map(|lane| Counted {
                lane: *lane,
                sent: self.sent[*lane as usize].load(Ordering::Relaxed),
                received: self.received[*lane as usize].load(Ordering::Relaxed),
            })
            .collect()
    }

    /// The still players' poses views held back so far.
    pub(crate) fn held_count(&self) -> u64 {
        self.held.load(Ordering::Relaxed)
    }
}

/// A stream whose bytes are counted on a lane: the lane it starts on until
/// [`Metered::lane`]'s handle names another (once the stream's first line is read).
pub(crate) struct Metered<S> {
    inner: S,
    lane: Arc<AtomicU8>,
    traffic: Arc<Traffic>,
}

impl<S> Metered<S> {
    pub(crate) fn new(inner: S, traffic: Arc<Traffic>) -> Self {
        Self {
            inner,
            lane: Arc::new(AtomicU8::new(Lane::Session as u8)),
            traffic,
        }
    }

    /// The stream itself: from now on its bytes are counted by whoever has it.
    pub(crate) fn into_inner(self) -> S {
        self.inner
    }

    /// The handle that sets the lane this stream's bytes are counted on from then.
    pub(crate) fn lane(&self) -> LaneHandle {
        LaneHandle(Arc::clone(&self.lane))
    }

    fn current(&self) -> Lane {
        Lane::from_index(self.lane.load(Ordering::Relaxed))
    }
}

/// Sets the lane of a [`Metered`] stream from outside it (the stream itself is inside a wire).
pub(crate) struct LaneHandle(Arc<AtomicU8>);

impl LaneHandle {
    pub(crate) fn set(&self, lane: Lane) {
        self.0.store(lane as u8, Ordering::Relaxed);
    }
}

impl<S: Read> Read for Metered<S> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.traffic.received(self.current(), read);
        Ok(read)
    }
}

impl<S: Write> Write for Metered<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(bytes)?;
        self.traffic.sent(self.current(), written);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<S: Duplex> Duplex for Metered<S> {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.inner.set_read_timeout(timeout)
    }

    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.inner.set_write_timeout(timeout)
    }

    fn set_priority(&mut self, priority: i32) {
        self.inner.set_priority(priority);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::Wire;

    #[test]
    fn a_stream_is_counted_on_the_lane_its_first_line_names() {
        let traffic = Arc::new(Traffic::default());
        let (ours, theirs) = romevi_link::memory::pipe();
        let metered = Metered::new(ours, Arc::clone(&traffic));
        let lane = metered.lane();
        let mut wire = Wire::over(metered).unwrap();
        let mut other = Wire::over(theirs).unwrap();
        other.write("FILES 20 key").unwrap();
        let hello = wire.read().unwrap();
        lane.set(Lane::of_hello(&hello));
        wire.write_with_bytes("DATA 3", b"abc").unwrap();
        assert_eq!(other.read_data().unwrap(), b"abc");
        let counted = traffic.read();
        let of = |lane: Lane| counted.iter().find(|c| c.lane == lane).copied().unwrap();
        // The first line came before the lane was known: the session's.
        assert_eq!(of(Lane::Session).received, "FILES 20 key\n".len() as u64);
        assert_eq!(of(Lane::Files).sent, ("DATA 3\n".len() + 3) as u64);
        assert_eq!(
            of(Lane::Pushes),
            Counted {
                lane: Lane::Pushes,
                sent: 0,
                received: 0
            }
        );
    }

    #[test]
    fn lanes_are_named_by_the_first_line_and_counts_add_up() {
        assert_eq!(Lane::of_hello("LISTEN 20 1 key"), Lane::Pushes);
        assert_eq!(Lane::of_hello("FILES 20 assets"), Lane::Files);
        assert_eq!(Lane::of_hello("LAUNCHER 1"), Lane::Launcher);
        assert_eq!(Lane::of_hello("PUBLIC 1"), Lane::Lookups);
        assert_eq!(Lane::of_hello("JOIN 20 name key"), Lane::Session);
        let traffic = Traffic::default();
        traffic.sent(Lane::Players, 100);
        traffic.sent(Lane::Players, 20);
        traffic.received(Lane::Voice, 7);
        traffic.held(0);
        traffic.held(3);
        let counted = traffic.read();
        assert_eq!(counted.len(), LANES.len());
        assert_eq!((counted[0].lane, counted[0].sent), (Lane::Players, 120));
        let voice = LANES.iter().position(|lane| *lane == Lane::Voice).unwrap();
        assert_eq!(counted[voice].received, 7);
        assert_eq!(traffic.held_count(), 3);
        // Every lane is its own index.
        for (index, lane) in LANES.iter().enumerate() {
            assert_eq!(Lane::from_index(index as u8), *lane);
        }
    }
}

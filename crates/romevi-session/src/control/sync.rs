// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state on the datagram lane: a game's syncs, the server's views, and the deltas
//! both build on.

use super::Connection;
use crate::{
    Error, PlayerId, Transform, datagram, entity,
    error::{closed, transport},
    motion, state,
};
use romevi_quic::Reason;
use std::{
    io,
    time::{Duration, Instant},
};

/// How soon a sync that went out is sent again while no view has come.
const SYNC_AGAIN: Duration = Duration::from_millis(250);
/// How soon a sync that could not go out is tried again.
const SYNC_RETRY: Duration = Duration::from_millis(5);

/// One view from the server, read: when it was made (the server's milliseconds), the roster's
/// revision, the world, every player in range with their state, and every shared entity the
/// game knows of now.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub time: u32,
    pub revision: u64,
    pub world_epoch: u64,
    pub players: Vec<(PlayerId, Option<Transform>)>,
    pub entities: Vec<entity::Shared>,
}

/// What the server has of the entities a game reported once it confirmed a sync: each one's
/// generation and body.
type Reported = std::collections::BTreeMap<entity::EntityId, (u32, entity::PackedBody)>;

/// What a connection keeps to send and read deltas: its own samples and reports by number, and
/// what it knew after each view it decoded.
#[derive(Default)]
pub(crate) struct Deltas {
    sent: state::Baselines<Option<state::Packed>>,
    reported: state::Baselines<Reported>,
    /// The last sample of ours the server decoded.
    acked: u32,
    views: state::Baselines<state::Seen>,
    /// The newest view decoded.
    newest: u32,
}

impl Deltas {
    /// The bytes of a sync: the sample against the last one the server decoded, when it is
    /// still kept, and the reports of the entities `simulated` that changed since then.
    pub(crate) fn sync(
        &mut self,
        epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
    ) -> Vec<u8> {
        let sample = pose.map(state::Packed::pack);
        self.sent.keep(sequence, sample);
        let base = self
            .sent
            .get(self.acked)
            .filter(|_| self.acked != 0 && self.acked != sequence)
            .flatten();
        let confirmed = (self.acked != 0)
            .then(|| self.reported.get(self.acked))
            .flatten()
            .unwrap_or_default();
        let reports: Vec<entity::Report> = simulated
            .iter()
            .filter(|report| confirmed.get(&report.id) != Some(&(report.generation, report.body)))
            .take(state::MAX_REPORTS)
            .copied()
            .collect();
        // What the server has once it confirms this sync: what it had, and these.
        let mut after: Reported = simulated
            .iter()
            .filter_map(|report| Some((report.id, *confirmed.get(&report.id)?)))
            .collect();
        for report in &reports {
            after.insert(report.id, (report.generation, report.body));
        }
        self.reported.keep(sequence, after);
        state::Sync {
            epoch,
            sequence,
            ack: self.newest,
            base: self.acked,
            sample,
            reports,
        }
        .encode(base.as_ref())
    }

    /// Read a view's bytes. An older view than the newest is still read (its samples are history).
    /// A view that cannot be read changes nothing.
    pub(crate) fn view(&mut self, bytes: &[u8]) -> Result<Update, Error> {
        let view = state::View::decode(bytes, |number| self.views.get(number))?;
        let before = (view.base != 0)
            .then(|| self.views.get(view.base))
            .flatten();
        let seen = view.seen(before.as_ref());
        let entities = seen
            .entities
            .iter()
            .map(|(id, packed)| entity::Shared::read(*id, packed))
            .collect::<Result<Vec<_>, Error>>()?;
        let players = view
            .players
            .iter()
            .map(|(id, sample)| {
                Ok((
                    *id,
                    match sample {
                        Some(sample) => Some(sample.unpack()?),
                        None => None,
                    },
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        self.views.keep(view.number, seen);
        if motion::newer(view.number, self.newest) || self.newest == 0 {
            self.newest = view.number;
        }
        if view.ack != 0 && (self.acked == 0 || motion::newer(view.ack, self.acked)) {
            self.acked = view.ack;
        }
        Ok(Update {
            time: view.time,
            revision: view.revision,
            world_epoch: view.epoch,
            players,
            entities,
        })
    }

    /// Read the datagrams of views that came, oldest first. One that cannot be read (its
    /// baseline is gone, or it carries what this side refuses) is left out and adds one to
    /// `unread`.
    pub(crate) fn read_all(&mut self, datagrams: Vec<Vec<u8>>, unread: &mut u64) -> Vec<Update> {
        let mut updates = Vec::with_capacity(datagrams.len());
        for bytes in datagrams {
            match self.view(&bytes) {
                Ok(update) => updates.push(update),
                Err(_) => *unread = unread.saturating_add(1),
            }
        }
        updates
    }

    /// The seat was taken back: the server kept none of this.
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Connection {
    /// The datagrams that arrived: answers to this game's syncs, kept until taken.
    fn receive(&mut self, now: Instant) -> Result<(), Error> {
        while let Some(bytes) = self.quic.try_recv_datagram().map_err(transport)? {
            self.lane.incoming(&bytes, now)?;
        }
        Ok(())
    }

    /// Send this game's player's state (`pose`, numbered `sequence`, in the world of
    /// `world_epoch`) and read the players near it: the views that arrived since the last call,
    /// oldest first. Datagrams carry both, so an answer arrives later: a call may return none.
    pub fn synchronize(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
    ) -> Result<Vec<Update>, Error> {
        self.synchronize_with(world_epoch, sequence, pose, &[])
    }

    /// [`Connection::synchronize`] with the state of the entities this game simulates, as the
    /// server last gave them to it (their generation): those that changed since the server last
    /// confirmed a sync are sent, at most [`state::MAX_REPORTS`], in the order given.
    pub fn synchronize_with(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
    ) -> Result<Vec<Update>, Error> {
        self.send_sync(world_epoch, sequence, pose, simulated)?;
        Ok(self.views())
    }

    /// [`Connection::synchronize_with`], waiting up to `timeout` for the view that answers it
    /// (a tool's or a test's: the game never waits). The sync goes as soon as the lane allows,
    /// again if no answer came within a quarter of a second; the newest view is returned.
    pub fn synchronize_waiting(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
        timeout: Duration,
    ) -> Result<Update, Error> {
        let deadline = Instant::now() + timeout;
        let mut again = Instant::now();
        loop {
            let now = Instant::now();
            if now >= again {
                if self.send_sync(world_epoch, sequence, pose, simulated)? {
                    again = now + SYNC_AGAIN;
                } else {
                    again = now + SYNC_RETRY;
                }
            }
            if let Some(update) = self.views().pop() {
                return Ok(update);
            }
            if now >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "no view came").into());
            }
            match self.quic.recv_datagram(Some(again.min(deadline))) {
                Ok(bytes) => self.lane.incoming(&bytes, Instant::now())?,
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut && Reason::of(&error).is_none() => {}
                Err(error) => return Err(transport(error).into()),
            }
        }
    }

    /// Send this game's state as a sync datagram if the lane allows one now; whether it went.
    fn send_sync(
        &mut self,
        world_epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
    ) -> Result<bool, Error> {
        if let Some(reason) = self.quic.closed() {
            return Err(closed(reason));
        }
        let bytes = self.deltas.sync(world_epoch, sequence, pose, simulated);
        let now = Instant::now();
        self.receive(now)?;
        let Some((number, datagram)) = self.lane.outgoing(datagram::MOTION, &bytes, now)? else {
            return Ok(false);
        };
        self.quic.send_datagram(&datagram).map_err(transport)?;
        self.lane.sent(datagram::MOTION, number, true, now);
        Ok(true)
    }

    /// The views that arrived since the last call, oldest first.
    fn views(&mut self) -> Vec<Update> {
        let datagrams = self.lane.take();
        self.deltas.read_all(datagrams, &mut self.unread_views)
    }

    /// The views from the server that could not be read, in all, since this connection was
    /// made; it only grows. The game's log reports them.
    pub fn skipped_views(&self) -> u64 {
        self.unread_views
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_that_cannot_be_read_are_counted_and_change_nothing() {
        let mut deltas = Deltas::default();
        let mut unread = 0u64;
        let first = state::View {
            number: 4,
            time: 500,
            base: 0,
            ack: 0,
            revision: 2,
            epoch: 1,
            players: Vec::new(),
            entities: Vec::new(),
        };
        let read = deltas.read_all(vec![first.encode(None)], &mut unread);
        assert_eq!(read.len(), 1);
        assert_eq!(unread, 0);
        assert_eq!((deltas.newest, deltas.acked), (4, 0));
        // Garbage, nothing at all, and a delta on a view this side never had.
        let orphan = state::View {
            number: 6,
            base: 5,
            ..first.clone()
        };
        let known = state::Seen::default();
        let junk = vec![vec![0xA5; 9], Vec::new(), orphan.encode(Some(&known))];
        assert!(deltas.read_all(junk, &mut unread).is_empty());
        assert_eq!(unread, 3);
        assert_eq!((deltas.newest, deltas.acked), (4, 0));
        assert!(deltas.views.get(6).is_none());
        // The kept view is still a baseline: a delta on it reads, and adds nothing to the count.
        let next = state::View {
            number: 7,
            base: 4,
            ..first.clone()
        };
        let base = deltas.views.get(4);
        let read = deltas.read_all(vec![next.encode(base.as_ref())], &mut unread);
        assert_eq!(read.len(), 1);
        assert_eq!(unread, 3);
        assert_eq!(deltas.newest, 7);
    }
}

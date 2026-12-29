// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state on the datagram lane: this game's syncs and the server's views.

use super::Connection;
use super::exchange::Exchange;
use crate::Stream;
use crate::error::{closed, transport};
use romevi_quic::Reason;
use romevi_session::{Error, Transform, Update, datagram, entity};
use std::{
    io,
    time::{Duration, Instant},
};

/// How soon a sync that went out is sent again while no view has come.
const SYNC_AGAIN: Duration = Duration::from_millis(250);
/// How soon a sync that could not go out is tried again.
const SYNC_RETRY: Duration = Duration::from_millis(5);

impl Connection {
    /// The datagrams that arrived: answers to this game's syncs and other players' body poses,
    /// kept until taken, and frames of the voice lane (`Connection::voice_lane`).
    /// Those a voice worker read come first, with when they arrived.
    pub(super) fn receive(&mut self, now: Instant) -> Result<(), Error> {
        self.read_by_voice()?;
        while let Some(bytes) = self.quic.try_recv_datagram().map_err(transport)? {
            self.arrived(&bytes, now)?;
        }
        Ok(())
    }

    /// The datagrams of other lanes a voice worker read (`VoiceLane::wait`), to their lanes as
    /// if read here when they arrived.
    fn read_by_voice(&mut self) -> Result<(), Error> {
        for (at, bytes) in self.voice.take_others() {
            self.arrived(&bytes, at)?;
        }
        Ok(())
    }

    /// One datagram that arrived, to its lane: the voice lane's wait for the voice worker.
    pub(super) fn arrived(&mut self, bytes: &[u8], now: Instant) -> Result<(), Error> {
        if datagram::voice::is_voice(bytes) {
            self.voice.arrived(bytes.to_vec());
            return Ok(());
        }
        if bytes.first() == Some(&datagram::BODY_POSE) {
            self.body_poses.incoming(bytes, now);
            return Ok(());
        }
        self.lane.incoming(bytes, now)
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
    ///
    /// [`state::MAX_REPORTS`]: romevi_session::state::MAX_REPORTS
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
            // A view a voice worker read is not missed.
            self.read_by_voice()?;
            if let Some(update) = self.views().pop() {
                return Ok(update);
            }
            if now >= deadline {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "no view came").into());
            }
            // While a voice worker reads too, look at what it kept at least this often.
            let mut until = again.min(deadline);
            if self.voice.pumped() {
                until = until.min(now + SYNC_RETRY);
            }
            match self.quic.recv_datagram(Some(until)) {
                Ok(bytes) => self.arrived(&bytes, Instant::now())?,
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut && Reason::of(&error).is_none() => {}
                Err(error) => return Err(transport(error).into()),
            }
        }
    }

    /// This game's syncs go every `spacing` from now on: what the server said it takes
    /// ([`romevi_session::features::Features::sync_spacing`]).
    pub fn sync_every(&mut self, spacing: Duration) {
        self.lane.every(spacing);
        self.deltas.every(spacing);
    }

    /// The views that arrived since they were last read, oldest first, without sending anything:
    /// for a game that waits between two syncs.
    pub fn arrived_views(&mut self) -> Result<Vec<Update>, Error> {
        self.receive(Instant::now())?;
        Ok(self.views())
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
        // The server is there and answers no request any more: as good as lost.
        if self.control.lost() {
            return Err(Exchange::<Stream>::given_up());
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

    /// The connection's round-trip estimate now (none while the transport has none): what the
    /// game's shared clock adds half of to the views' clock.
    pub fn round_trip(&self) -> Option<std::time::Duration> {
        self.quic.rtt()
    }
}

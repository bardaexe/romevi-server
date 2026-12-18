// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' body poses on their datagram lane: this game's player's going up, the others' coming
//! down (`romevi_session::body_pose::lane`).

use super::Connection;
use crate::error::{closed, transport};
use romevi_quic::Reason;
use romevi_session::Error;
use romevi_session::body_pose::lane::{self, Arrived};
use std::io;
use std::time::{Duration, Instant};

impl Connection {
    /// Send this game's player's body pose (its bytes, `romevi_session::body_pose::BodyPose`).
    /// Nothing answers it and nothing sends it again: the next pose replaces a lost one.
    pub fn send_body_pose(&mut self, pose: &[u8]) -> Result<(), Error> {
        if let Some(reason) = self.quic.closed() {
            return Err(closed(reason));
        }
        self.body_pose_sequence = self.body_pose_sequence.wrapping_add(1).max(1);
        let datagram = lane::up(self.body_pose_sequence, pose)?;
        self.quic.send_datagram(&datagram).map_err(transport)?;
        Ok(())
    }

    /// The other players' body poses that came since the last call: the newest of each.
    pub fn body_poses(&mut self) -> Result<Vec<Arrived>, Error> {
        self.receive(Instant::now())?;
        Ok(self.body_poses.take())
    }

    /// [`Connection::body_poses`], waiting up to `timeout` for at least one (a tool's or a
    /// test's: the game never waits). None when none came.
    pub fn body_poses_waiting(&mut self, timeout: Duration) -> Result<Vec<Arrived>, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            let poses = self.body_poses()?;
            if !poses.is_empty() || Instant::now() >= deadline {
                return Ok(poses);
            }
            match self.quic.recv_datagram(Some(deadline)) {
                Ok(bytes) => self.arrived(&bytes, Instant::now())?,
                Err(error)
                    if error.kind() == io::ErrorKind::TimedOut && Reason::of(&error).is_none() => {}
                Err(error) => return Err(transport(error).into()),
            }
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' body poses through the server: a game's own taken from its datagram, and the others'
//! passed on with its view (`crate::world::body_poses`). The poses' board has a lock of its own,
//! taken alone: never under the world's lock or a viewer's, and nothing is taken under it.

use std::time::Instant;

use romevi_session::body_pose::lane;
use romevi_session::{PlayerId, datagram};

use crate::app::{Hub, Requester};
use crate::world::body_poses::board::Refused;
use crate::world::features::{BODY_POSE_CLIPS, BODY_POSES};

impl Hub {
    /// Whether the owner's switch `(name, default)` is on now.
    fn switch_on(&self, (name, default): (&str, bool)) -> bool {
        self.convars
            .read()
            .ok()
            .and_then(|convars| {
                convars
                    .get(name)
                    .and_then(|value| crate::config::switch(value))
            })
            .unwrap_or(default)
    }

    /// A datagram of `member`'s connection on the poses' lane, which came at `now`: their pose,
    /// kept when the owner shares poses and it is one.
    pub(crate) fn body_pose_arrived(
        &self,
        member: &Requester,
        bytes: &[u8],
        now: Instant,
    ) -> Result<(), Refused> {
        if !self.switch_on(BODY_POSES) {
            return Ok(());
        }
        let packet = datagram::decode(bytes).map_err(|_| Refused::Malformed)?;
        let (sequence, pose) = lane::read_up(&packet).ok_or(Refused::Malformed)?;
        let clips = self.switch_on(BODY_POSE_CLIPS);
        self.body_poses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .arrived(member.id, sequence, (pose, clips), now)
    }

    /// The poses to pass `viewer`'s game with the view it was just sent, as datagrams: of the
    /// players it is shown (`others`, each with how far they are in metres), the ones due.
    pub(crate) fn body_poses_due(
        &self,
        viewer: PlayerId,
        others: &[(PlayerId, f32)],
        now: Instant,
    ) -> Vec<Vec<u8>> {
        let on = self.switch_on(BODY_POSES);
        let mut board = self.body_poses.lock().unwrap_or_else(|e| e.into_inner());
        if !on {
            if board.players() > 0 {
                board.clear();
            }
            return Vec::new();
        }
        board
            .round(viewer, others, now)
            .into_iter()
            .filter_map(|passed| lane::down(passed.sender, passed.sequence, &passed.bytes).ok())
            .collect()
    }
}

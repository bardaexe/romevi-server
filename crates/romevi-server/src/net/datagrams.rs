// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state and speech as QUIC datagrams: the `romevi-state` thread takes each datagram
//! from the endpoint, answers a game's sync ([`Hub::sync`]) and sends the view back in up to nine
//! parts, then the other players' body poses due with it, one datagram each; a game's own body
//! pose is kept for the others ([`Hub::body_pose_arrived`]); each frame of speech is handed on to
//! those who hear it (`crate::net::voice`). The connection is the seat (bound when `JOIN` or
//! `RESUME` succeeded on it); TLS authenticates every datagram and QUIC stops replays, so only
//! the sequence is checked here.
use crate::app::{Arrival, Hub, Requester};
use crate::net::traffic::Lane;
use romevi_session::{
    Error,
    datagram::{self, Answer, Pace, SPACING, TAKEN_EARLY, voice},
};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
/// The largest sync a game sends: a full sample, its header and its reports.
const MAX_SYNC: usize = 64
    + romevi_session::state::MAX_ENTRY
    + romevi_session::state::MAX_REPORTS * romevi_session::state::MAX_REPORT_BYTES;
/// How long the state thread waits for a datagram before it looks whether the server is gone.
const POLL: Duration = Duration::from_secs(1);

/// A seat's syncs: the newest sequence taken, and the pace they are taken at.
pub(crate) struct Peer {
    last: Option<u32>,
    pace: Pace,
}

impl Default for Peer {
    fn default() -> Self {
        Self {
            last: None,
            pace: Pace::new(Instant::now()),
        }
    }
}

impl Peer {
    /// Take a sync numbered `sequence` at `now`: only a newer one, and one every [`SPACING`] on
    /// average. A line bunches together what a game sent evenly, so one may come up to
    /// [`TAKEN_EARLY`] before it is due.
    pub(crate) fn take(&mut self, sequence: u32, now: Instant) -> Result<(), Error> {
        if self.last.is_some_and(|last| sequence <= last) || !self.pace.allows(now, TAKEN_EARLY) {
            return Err(Error::Rate);
        }
        self.last = Some(sequence);
        self.pace.went(now, SPACING);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

/// Starts the `romevi-state` thread: it answers the games' syncs until the endpoint closes or
/// the server is gone.
pub(crate) fn start(shared: &Arc<Hub>) -> std::io::Result<()> {
    let endpoint = shared.endpoint.clone();
    let server = Arc::downgrade(shared);
    thread::Builder::new()
        .name("romevi-state".into())
        .spawn(move || {
            // Every answer's datagrams are written into this one buffer.
            let mut answer = Answer::default();
            let mut poses = Vec::new();
            loop {
                let (connection, bytes) = match endpoint.recv_datagram(Some(Instant::now() + POLL))
                {
                    Ok(received) => received,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::TimedOut
                            && romevi_quic::Reason::of(&error).is_none() =>
                    {
                        if server.strong_count() == 0 {
                            return;
                        }
                        continue;
                    }
                    Err(_) => return,
                };
                let Some(shared) = server.upgrade() else {
                    return;
                };
                let Some((id, number)) = shared.seat_of(&connection) else {
                    continue;
                };
                let member = Requester {
                    id,
                    connection: number,
                };
                if voice::is_voice(&bytes) {
                    shared.traffic.received(Lane::Voice, bytes.len());
                    shared.hand_on_voice(&member, &bytes, Instant::now());
                    continue;
                }
                if bytes.first() == Some(&datagram::BODY_POSE) {
                    shared.traffic.received(Lane::BodyPoses, bytes.len());
                    let _ = shared.body_pose_arrived(&member, &bytes, Instant::now());
                    continue;
                }
                shared.traffic.received(Lane::Players, bytes.len());
                if shared
                    .answer_datagram(&member, &bytes, Instant::now(), (&mut answer, &mut poses))
                    .is_err()
                {
                    continue;
                }
                shared.observe_link(id, Instant::now(), || connection.rtt());
                for part in answer.parts() {
                    if connection.send_datagram(part).is_err() {
                        break;
                    }
                    // The view's bytes are counted where it is made; here its datagram's header.
                    shared.traffic.sent(Lane::Players, datagram::HEADER);
                }
                for pose in poses.drain(..) {
                    if connection.send_datagram(&pose).is_err() {
                        break;
                    }
                    shared.traffic.sent(Lane::BodyPoses, pose.len());
                }
            }
        })?;
    Ok(())
}

impl Hub {
    /// A frame of speech of `member`'s connection: sent on to each connection that hears it.
    /// A frame that is refused, or a listener whose connection cannot take it, is dropped.
    fn hand_on_voice(&self, member: &Requester, bytes: &[u8], now: Instant) {
        let Ok(packet) = datagram::decode(bytes) else {
            return;
        };
        let Ok(frames) = self.voice_datagram(member, &packet, now) else {
            return;
        };
        // Sent outside the lock of the connections, as every other send.
        let sends: Vec<(romevi_quic::Connection, Vec<u8>)> = {
            let links = self.links.lock().unwrap_or_else(|e| e.into_inner());
            frames
                .into_iter()
                .filter_map(|(number, frame)| Some((links.by_number.get(&number)?.clone(), frame)))
                .collect()
        };
        for (quic, frame) in sends {
            // A listener whose connection cannot take it loses this frame alone.
            if quic.send_datagram(&frame).is_ok() {
                self.traffic.sent(Lane::Voice, frame.len());
            }
        }
    }

    /// A datagram of `member`'s connection: a sync, answered with the member's view in parts,
    /// written into `answer` in place of the last answer's, and the body poses due with it put
    /// into `poses` (one datagram each).
    pub(crate) fn answer_datagram(
        &self,
        member: &Requester,
        bytes: &[u8],
        now: Instant,
        (answer, poses): (&mut Answer, &mut Vec<Vec<u8>>),
    ) -> Result<(), Error> {
        let packet = datagram::decode(bytes)?;
        if packet.lane != datagram::MOTION
            || packet.response
            || packet.count != 1
            || packet.part != 0
            || packet.payload.is_empty()
            || packet.payload.len() > MAX_SYNC
        {
            return Err(Error::BadFrame);
        }
        // The sequence and the launcher lease are looked at in the sync's own lock.
        let arrival = Arrival {
            sequence: packet.sequence,
            at: now,
        };
        let answered = self.sync_arrived(member, packet.payload, Some(arrival))?;
        if answered.view.len() > romevi_session::FRAME_LIMIT {
            return Err(Error::BadFrame);
        }
        answer.write(packet.lane, packet.sequence, &answered.view)?;
        poses.clear();
        poses.extend(self.body_poses_due(member.id, &answered.nearby, now));
        Ok(())
    }

    /// [`Hub::answer_datagram`] into an answer of its own, each datagram its own bytes: for the
    /// tests.
    #[cfg(test)]
    pub(crate) fn datagram_answer(
        &self,
        member: &Requester,
        bytes: &[u8],
        now: Instant,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let mut answer = Answer::default();
        let mut poses = Vec::new();
        self.answer_datagram(member, bytes, now, (&mut answer, &mut poses))?;
        Ok(answer.parts().map(<[u8]>::to_vec).chain(poses).collect())
    }
}

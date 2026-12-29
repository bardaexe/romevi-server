// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state and speech as QUIC datagrams. The server's lanes (threads `romevi-lane-<n>`,
//! `romevi_quic::Endpoint::serve_datagrams`) take them, each lane those of its own players and
//! one player's in the order they came: the syncs waiting in a lane's turn are answered
//! together ([`Hub::answer_syncs`]), each view sent back in up to nine parts, then the other
//! players' body poses due with it, one datagram each; a game's own body pose is kept for the
//! others ([`Hub::body_pose_arrived`]); each frame of speech is handed on to those who hear it
//! (`crate::net::voice`). The connection is the seat (bound when `JOIN` or `RESUME` succeeded
//! on it); TLS authenticates every datagram and QUIC stops replays, so only the sequence is
//! checked here.
use crate::app::{Arrival, Hub, Outcome, Requester, Waiting, threads};
use crate::net::traffic::Lane;
use romevi_quic::Datagram;
use romevi_session::{
    Error,
    datagram::{self, Answer, Pace, TAKEN_EARLY, voice},
};
use std::{
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
/// The largest sync a game sends: a full sample, its header and its reports.
const MAX_SYNC: usize = 64
    + romevi_session::state::MAX_ENTRY
    + romevi_session::state::MAX_REPORTS * romevi_session::state::MAX_REPORT_BYTES;
/// What the lanes' threads are called; each has its number after it.
const LANE: &str = "romevi-lane";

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
    /// Take a sync numbered `sequence` at `now`: only a newer one, and one every `spacing` on
    /// average. A line bunches together what a game sent evenly, so one may come up to
    /// [`TAKEN_EARLY`] before it is due.
    pub(crate) fn take(
        &mut self,
        (sequence, now): (u32, Instant),
        spacing: Duration,
    ) -> Result<(), Error> {
        if self.last.is_some_and(|last| sequence <= last) || !self.pace.allows(now, TAKEN_EARLY) {
            return Err(Error::Rate);
        }
        self.last = Some(sequence);
        self.pace.went(now, spacing);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

/// Starts the lanes: they answer the games' syncs until the endpoint closes.
pub(crate) fn start(shared: &Arc<Hub>) -> std::io::Result<()> {
    let set = Some(shared.threads.load(Ordering::Acquire)).filter(|threads| *threads > 0);
    let processors = threads::processors();
    let lanes = threads::lanes(set, processors);
    info!(
        "server",
        "up to {lanes} threads answer the players, as many as they need at a time ({})",
        match set {
            Some(_) => "server.threads in server.toml".to_owned(),
            None => format!(
                "this machine gives the server {processors} processors, one is kept for everything else"
            ),
        }
    );
    shared.endpoint.serve_datagrams((lanes, LANE), |_| {
        let server = Arc::downgrade(shared);
        let mut buffers = Buffers::default();
        move |turn: &[Datagram]| {
            if let Some(shared) = server.upgrade() {
                shared.take_datagrams(turn, &mut buffers);
            }
        }
    })
}

/// What one lane writes its answers into, kept from answer to answer.
#[derive(Default)]
struct Buffers {
    /// Every answer's datagrams.
    answer: Answer,
}

/// A sync that came as a datagram: which one of the turn's, and its number.
struct Sync<'a> {
    datagram: &'a Datagram,
    sequence: u32,
}

impl Hub {
    /// The datagrams of one lane's turn, those of each connection in the order they came: the
    /// syncs are answered together, a body pose is kept for the others, a frame of speech
    /// handed on. One of a connection without a seat is dropped.
    fn take_datagrams(&self, turn: &[Datagram], buffers: &mut Buffers) {
        let (mut syncs, mut waiting) = (Vec::new(), Vec::new());
        for datagram in turn {
            let Some((id, connection)) = self.seat_of(&datagram.connection) else {
                continue;
            };
            let member = Requester { id, connection };
            let (bytes, at) = (&datagram.bytes[..], datagram.at);
            if voice::is_voice(bytes) {
                self.traffic.received(Lane::Voice, bytes.len());
                self.hand_on_voice(&member, bytes, at);
            } else if bytes.first() == Some(&datagram::BODY_POSE) {
                self.traffic.received(Lane::BodyPoses, bytes.len());
                let _ = self.body_pose_arrived(&member, bytes, at);
            } else {
                self.traffic.received(Lane::Players, bytes.len());
                if let Ok((sequence, bytes)) = sync_in(bytes) {
                    syncs.push(Sync { datagram, sequence });
                    waiting.push(Waiting {
                        member,
                        bytes,
                        arrival: Some(Arrival { sequence, at }),
                    });
                }
            }
        }
        if waiting.is_empty() {
            return;
        }
        let outcomes = self.answer_syncs(&waiting);
        for ((sync, waiting), outcome) in syncs.iter().zip(&waiting).zip(outcomes) {
            if let Ok(Outcome::Answered(answered)) = outcome {
                self.send_answer(sync, (&waiting.member, &answered), &mut buffers.answer);
            }
        }
    }

    /// Sends the view that answers `sync`, and the body poses due with it.
    fn send_answer(
        &self,
        sync: &Sync<'_>,
        (member, answered): (&Requester, &crate::app::Answered),
        answer: &mut Answer,
    ) {
        let (connection, now) = (&sync.datagram.connection, Instant::now());
        if answered.view.len() > romevi_session::FRAME_LIMIT
            || answer
                .write(datagram::MOTION, sync.sequence, &answered.view)
                .is_err()
        {
            return;
        }
        self.observe_link(member.id, now, || connection.rtt());
        for part in answer.parts() {
            if connection.send_datagram(part).is_err() {
                return;
            }
            // The view's bytes are counted where it is made; here its datagram's header.
            self.traffic.sent(Lane::Players, datagram::HEADER);
        }
        for pose in self.body_poses_due(member.id, &answered.nearby, now) {
            if connection.send_datagram(&pose).is_err() {
                return;
            }
            self.traffic.sent(Lane::BodyPoses, pose.len());
        }
    }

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
            let links = self.links.read().unwrap_or_else(|e| e.into_inner());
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

    /// A sync's datagram of `member`'s connection, answered: its view in parts, then the body
    /// poses due with it, each datagram its own bytes; none when the next sync gets the view:
    /// for the tests.
    #[cfg(test)]
    pub(crate) fn datagram_answer(
        &self,
        member: &Requester,
        bytes: &[u8],
        now: Instant,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let (sequence, bytes) = sync_in(bytes)?;
        let waiting = Waiting {
            member: *member,
            bytes,
            arrival: Some(Arrival { sequence, at: now }),
        };
        let Outcome::Answered(answered) = self.answer_syncs(&[waiting]).remove(0)? else {
            return Ok(Vec::new());
        };
        let mut answer = Answer::default();
        answer.write(datagram::MOTION, sequence, &answered.view)?;
        let poses = self.body_poses_due(member.id, &answered.nearby, now);
        Ok(answer.parts().map(<[u8]>::to_vec).chain(poses).collect())
    }
}

/// The sync in a datagram: its number and its bytes; anything else is refused.
fn sync_in(bytes: &[u8]) -> Result<(u32, &[u8]), Error> {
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
    Ok((packet.sequence, packet.payload))
}

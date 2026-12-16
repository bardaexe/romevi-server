// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state as QUIC datagrams: the `romevi-state` thread takes each datagram from the
//! endpoint, answers a game's sync ([`Hub::sync`]) and sends the view back in up to nine
//! parts. The connection is the seat (bound when `JOIN` or `RESUME` succeeded on it); TLS
//! authenticates every datagram and QUIC stops replays, so only the sequence is checked here.
use crate::app::{Hub, Requester};
use romevi_session::{
    Error,
    datagram::{self, Packet},
};
use std::{
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
/// The largest sync a game sends: a full sample, its header and its reports.
const MAX_SYNC: usize = 64
    + romevi_session::state::MAX_ENTRY
    + romevi_session::state::MAX_REPORTS * romevi_session::state::MAX_REPORT_BYTES;
/// The least time between two syncs of one seat.
const GAP: Duration = Duration::from_millis(50);
/// How long the state thread waits for a datagram before it looks whether the server is gone.
const POLL: Duration = Duration::from_secs(1);

/// A seat's syncs: the newest sequence taken, and when the next may be taken.
pub(crate) struct Peer {
    last: Option<u32>,
    next: Instant,
}

impl Default for Peer {
    fn default() -> Self {
        Self {
            last: None,
            next: Instant::now(),
        }
    }
}

impl Peer {
    /// Take a sync numbered `sequence` at `now`: only a newer one, and not sooner than [`GAP`]
    /// after the last.
    fn take(&mut self, sequence: u32, now: Instant) -> Result<(), Error> {
        if self.last.is_some_and(|last| sequence <= last) || now < self.next {
            return Err(Error::Rate);
        }
        self.last = Some(sequence);
        self.next = now + GAP;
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
                let Ok(parts) = shared.datagram_answer(&member, &bytes, Instant::now()) else {
                    continue;
                };
                for part in parts {
                    if connection.send_datagram(&part).is_err() {
                        break;
                    }
                }
            }
        })?;
    Ok(())
}

impl Hub {
    /// A datagram of `member`'s connection: a sync, answered with the member's view in parts.
    pub(crate) fn datagram_answer(
        &self,
        member: &Requester,
        bytes: &[u8],
        now: Instant,
    ) -> Result<Vec<Vec<u8>>, Error> {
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
        {
            let mut lobby = self.lobby.lock().map_err(|_| Error::BadFrame)?;
            let seat = lobby
                .seats
                .get_mut(&member.id)
                .filter(|seat| seat.connection == member.connection && seat.left.is_none())
                .ok_or(Error::Key)?;
            if self.require_launcher.load(Ordering::Acquire)
                && !seat
                    .link
                    .launcher
                    .as_deref()
                    .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
            {
                return Err(Error::Launcher);
            }
            seat.link.datagram.take(packet.sequence, now)?;
        }
        let view = self.sync(member, packet.payload)?;
        if view.len() > romevi_session::FRAME_LIMIT {
            return Err(Error::BadFrame);
        }
        let chunks: Vec<&[u8]> = if view.is_empty() {
            vec![&[]]
        } else {
            view.chunks(datagram::CHUNK).collect()
        };
        let count = u8::try_from(chunks.len()).unwrap_or(u8::MAX);
        chunks
            .into_iter()
            .enumerate()
            .map(|(part, payload)| {
                datagram::encode(&Packet {
                    lane: packet.lane,
                    response: true,
                    sequence: packet.sequence,
                    part: u8::try_from(part).unwrap_or(u8::MAX),
                    count,
                    payload,
                })
            })
            .collect()
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state as QUIC datagrams: the `romevi-state` thread takes each datagram from the
//! endpoint, answers a game's sync ([`Shared::sync`]) and sends the view back in up to nine
//! parts. The connection is the seat (bound when `JOIN` or `RESUME` succeeded on it); TLS
//! authenticates every datagram and QUIC stops replays, so only the sequence is checked here.
use crate::{Requester, Shared};
use romevi_session::{
    Error,
    datagram::{self, Packet},
};
use std::{
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
/// The least time between two syncs of one seat.
const GAP: Duration = Duration::from_millis(50);
/// What a seat's syncs were: the newest sequence taken and when the next may come.
pub(super) struct Peer {
    sequence: [u32; 1],
    next: [Instant; 1],
}
impl Default for Peer {
    fn default() -> Self {
        Self {
            sequence: [0; 1],
            next: [Instant::now(); 1],
        }
    }
}
#[cfg(test)]
mod tests;
/// Start the `romevi-state` thread: it ends when the endpoint closes or the server is gone.
pub(crate) fn start(shared: &Arc<Shared>) -> std::io::Result<()> {
    let weak = Arc::downgrade(shared);
    let endpoint = shared.endpoint.clone();
    thread::Builder::new()
        .name("romevi-state".into())
        .spawn(move || {
            loop {
                let (connection, bytes) =
                    match endpoint.recv_datagram(Some(Instant::now() + Duration::from_secs(1))) {
                        Ok(received) => received,
                        Err(error)
                            if error.kind() == std::io::ErrorKind::TimedOut
                                && romevi_quic::Reason::of(&error).is_none() =>
                        {
                            if weak.strong_count() == 0 {
                                return;
                            }
                            continue;
                        }
                        Err(_) => return,
                    };
                let Some(server) = weak.upgrade() else {
                    return;
                };
                let Some((id, number)) = server.seat_of(&connection) else {
                    continue;
                };
                let member = Requester {
                    id,
                    connection: number,
                };
                if let Ok(parts) = server.datagram_answer(&member, &bytes, Instant::now()) {
                    for part in parts {
                        if connection.send_datagram(&part).is_err() {
                            break;
                        }
                    }
                }
            }
        })?;
    Ok(())
}
impl Shared {
    /// A datagram of `member`'s connection: a sync, answered with its view in parts. A sync not
    /// newer than the last one taken, or sooner than [`GAP`] after it, is dropped.
    pub(crate) fn datagram_answer(
        &self,
        member: &Requester,
        bytes: &[u8],
        now: Instant,
    ) -> Result<Vec<Vec<u8>>, Error> {
        let packet = datagram::decode(bytes)?;
        if packet.response
            || packet.count != 1
            || packet.part != 0
            || packet.payload.is_empty()
            || packet.payload.len() > crate::MAX_SYNC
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
                    .launcher
                    .as_deref()
                    .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
            {
                return Err(Error::Launcher);
            }
            let lane = usize::from(packet.lane);
            let peer = &mut seat.datagram;
            if packet.sequence <= peer.sequence[lane] || now < peer.next[lane] {
                return Err(Error::Rate);
            }
            peer.sequence[lane] = packet.sequence;
            peer.next[lane] = now + GAP;
        }
        let response = self.sync(member, packet.payload)?;
        if response.len() > romevi_session::FRAME_LIMIT {
            return Err(Error::BadFrame);
        }
        let count =
            u8::try_from(response.len().div_ceil(datagram::CHUNK)).map_err(|_| Error::BadFrame)?;
        response
            .chunks(datagram::CHUNK)
            .enumerate()
            .map(|(index, payload)| {
                datagram::encode(&Packet {
                    lane: packet.lane,
                    response: true,
                    sequence: packet.sequence,
                    part: u8::try_from(index).map_err(|_| Error::BadFrame)?,
                    count,
                    payload,
                })
            })
            .collect()
    }
}

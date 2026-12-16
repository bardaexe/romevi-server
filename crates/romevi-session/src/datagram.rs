// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state as QUIC datagrams (RFC 9221), the `MOTION` lane: a game's
//! [`crate::state::Sync`] and the server's [`crate::state::View`] in answer, in up to
//! [`MAX_PARTS`] parts. Events and packets use the push stream (`Connection::listen`).
//!
//! A datagram is an 8-byte header and its payload:
//!
//! ```text
//! [0]    lane        0 = MOTION (other values are dropped)
//! [1]    flags       bit 0: an answer (server to game)
//! [2..6] sequence    u32 little-endian, from 1, one more for each sync
//! [6]    part
//! [7]    count       1..=9
//! [8..]  payload     at most CHUNK (1000) bytes
//! ```
//!
//! The connection is the seat and TLS authenticates every byte, so the header names no player
//! and carries no MAC. The sequence stays: the server drops a sync not newer than the last, and
//! the game matches answers to what it sent.
use crate::Error;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
pub const CHUNK: usize = 1000; // B-a §10.1
pub const MAX_PARTS: u8 = 9; // B-a §10.1
/// The header's size.
pub const HEADER: usize = 8;
/// The largest datagram of the lane: what a 1200-byte QUIC packet carries.
pub const MAX_DATAGRAM: usize = HEADER + CHUNK;
pub const MOTION: u8 = 0; // B-a §10.1
const RESPONSE: u8 = 1;
#[derive(Debug, PartialEq, Eq)] pub struct Packet<'a> { pub lane: u8, pub response: bool, pub sequence: u32, pub part: u8, pub count: u8, pub payload: &'a [u8], } // B-a §10.2 Packet
pub fn encode(packet: &Packet<'_>) -> Result<Vec<u8>, Error> { let _ = packet; todo!("B-a §10.3 encode") }
pub fn decode(bytes: &[u8]) -> Result<Packet<'_>, Error> { let _ = bytes; todo!("B-a §10.4 decode") }
pub(crate) struct Lane { _todo: () } // B-a §10.6 Lane
impl Lane { // B-a stub
    pub(crate) fn new(now: Instant) -> Self { let _ = now; todo!("B-a §10.6 new") }
    pub(crate) fn take(&mut self) -> Vec<Vec<u8>> { todo!("B-a §10.6 take") }
    pub(crate) fn outgoing(&mut self, lane: u8, frame: &[u8], now: Instant) -> Result<Option<(u32, Vec<u8>)>, Error> { let _ = (lane, frame, now); todo!("B-a §10.6 outgoing") }
    pub(crate) fn sent(&mut self, lane: u8, sequence: u32, delivered: bool, now: Instant) { let _ = (lane, sequence, delivered, now); todo!("B-a §10.6 sent") }
    pub(crate) fn incoming(&mut self, bytes: &[u8], now: Instant) -> Result<(), Error> { let _ = (bytes, now); todo!("B-a §10.6 incoming") }
} // B-a stub
#[cfg(test)]
mod tests {
    use super::*; // B-a stub
    #[test]
    fn the_header_is_eight_bytes_and_every_field_is_checked() {
        let bytes = encode(&Packet {
            lane: MOTION,
            response: true,
            sequence: 0x0102_0304,
            part: 1,
            count: 2,
            payload: b"view",
        })
        .unwrap();
        assert_eq!(&bytes[..HEADER], &[0, 1, 4, 3, 2, 1, 1, 2]);
        assert_eq!(&bytes[HEADER..], b"view");
        let packet = decode(&bytes).unwrap();
        assert_eq!(
            (
                packet.response,
                packet.sequence,
                packet.part,
                packet.count,
                packet.payload
            ),
            (true, 0x0102_0304, 1, 2, &b"view"[..])
        );
        let change = |index: usize, value: u8| {
            let mut changed = bytes.clone();
            changed[index] = value;
            changed
        };
        // Another lane, unknown flags, sequence 0, a part past the count, too many parts.
        for bad in [
            change(0, 1),
            change(1, 2),
            [&[0, 1, 0, 0, 0, 0, 0, 1][..], b"x"].concat(),
            change(6, 2),
            [&[0, 1, 1, 0, 0, 0, 0, 10][..], b"x"].concat(),
        ] {
            assert!(decode(&bad).is_err(), "{bad:?}");
        }
        assert!(decode(&bytes[..HEADER - 1]).is_err());
        // A payload past CHUNK is neither written nor read.
        let big = vec![0; CHUNK + 1];
        let packet = Packet {
            lane: MOTION,
            response: false,
            sequence: 1,
            part: 0,
            count: 1,
            payload: &big,
        };
        assert!(encode(&packet).is_err());
        assert!(decode(&[&[0, 0, 1, 0, 0, 0, 0, 1][..], &big].concat()).is_err());
        assert_eq!(
            encode(&Packet {
                payload: &big[..CHUNK],
                ..packet
            })
            .unwrap()
            .len(),
            MAX_DATAGRAM
        );
    }
    #[test]
    fn the_lane_matches_answers_to_what_it_sent() {
        let start = Instant::now();
        let mut lane = Lane::new(start);
        let (sequence, bytes) = lane.outgoing(MOTION, b"sync", start).unwrap().unwrap();
        let sent = decode(&bytes).unwrap();
        assert_eq!(
            (sent.sequence, sent.response, sent.payload),
            (1, false, &b"sync"[..])
        );
        // Too soon for another.
        assert!(lane.outgoing(MOTION, b"sync", start).unwrap().is_none());
        lane.sent(MOTION, sequence, true, start);
        let answer = |sequence, part, count, payload: &[u8]| {
            encode(&Packet {
                lane: MOTION,
                response: true,
                sequence,
                part,
                count,
                payload,
            })
            .unwrap()
        };
        // An answer to nothing sent, or what is not an answer, is ignored.
        lane.incoming(&answer(9, 0, 1, b"stray"), start).unwrap();
        lane.incoming(&bytes, start).unwrap();
        assert!(lane.take().is_empty());
        // A two-part answer is put together.
        lane.incoming(&answer(1, 1, 2, b"view"), start).unwrap();
        assert!(lane.take().is_empty());
        lane.incoming(&answer(1, 0, 2, b"the "), start).unwrap();
        assert_eq!(lane.take(), vec![b"the view".to_vec()]);
        // Answered: the same sequence again is not.
        lane.incoming(&answer(1, 0, 1, b"again"), start).unwrap();
        assert!(lane.take().is_empty());
        // A datagram that did not go out waits for no answer.
        let later = start + Duration::from_millis(100);
        let (sequence, _) = lane.outgoing(MOTION, b"sync", later).unwrap().unwrap();
        lane.sent(MOTION, sequence, false, later);
        lane.incoming(&answer(sequence, 0, 1, b"view"), later)
            .unwrap();
        assert!(lane.take().is_empty());
    }

    /// A view of nine parts, answered to every sync over QUIC datagrams on a link that loses
    /// 10 % and reorders: each one the game takes is whole and newer than the last.
    #[test]
    fn a_nine_part_view_over_a_lossy_link_is_whole_or_skipped_and_never_older() {
        use romevi_quic::{Conditions, Config, Endpoint, Identity, MemoryNetwork, Trust};
        use std::time::Duration;
        let network = MemoryNetwork::new(17);
        let server_address = "10.0.0.1:46060".parse().unwrap();
        let identity = Identity::from_seed(&[3; 32]).unwrap();
        let server =
            Endpoint::server_on(network.link(server_address), &identity, Config::server()).unwrap();
        let client = Endpoint::client_on(
            network.link("10.0.0.2:50000".parse().unwrap()),
            Config::game(),
        )
        .unwrap();
        let game = client
            .connect(server_address, Trust::Key(identity.fingerprint()))
            .unwrap();
        let _accepted = server
            .accept(Some(std::time::Instant::now() + Duration::from_secs(3)))
            .unwrap();
        network.set_conditions(Conditions {
            loss: 0.10,
            reorder: 0.20,
            jitter: Duration::from_millis(15),
            ..Conditions::default()
        });
        // The answer to sync `n`: nine parts whose every byte says `n`.
        let view = |sequence: u32| -> Vec<u8> {
            let byte = (sequence % 251) as u8;
            vec![byte; CHUNK * 8 + 100]
        };
        let mut lane = Lane::new(Instant::now());
        let mut clock = Instant::now();
        let (mut delivered, mut newest) = (0, 0u8);
        let mut order = Vec::new();
        for _ in 0..60 {
            clock += Duration::from_millis(60);
            // After a run of losses the lane sends less often: then nothing goes this round.
            if let Some((sequence, bytes)) = lane.outgoing(MOTION, b"sync", clock).unwrap() {
                lane.sent(MOTION, sequence, true, clock);
                game.send_datagram(&bytes).unwrap();
            }
            // The server answers what arrives.
            let until = std::time::Instant::now() + Duration::from_millis(40);
            while let Ok((connection, bytes)) = server.recv_datagram(Some(until)) {
                let sync = decode(&bytes).unwrap();
                let answer = view(sync.sequence);
                for (part, payload) in answer.chunks(CHUNK).enumerate() {
                    let packet = encode(&Packet {
                        lane: MOTION,
                        response: true,
                        sequence: sync.sequence,
                        part: part as u8,
                        count: 9,
                        payload,
                    })
                    .unwrap();
                    connection.send_datagram(&packet).unwrap();
                }
            }
            let until = std::time::Instant::now() + Duration::from_millis(20);
            while let Ok(bytes) = game.recv_datagram(Some(until)) {
                lane.incoming(&bytes, clock).unwrap();
            }
            for whole in lane.take() {
                assert_eq!(whole.len(), CHUNK * 8 + 100);
                assert!(
                    whole.iter().all(|byte| *byte == whole[0]),
                    "a corrupted view"
                );
                order.push(whole[0]);
                delivered += 1;
                newest = whole[0];
            }
        }
        // Some views arrive whole, some are skipped, and the ones taken only ever go forward.
        assert!(delivered > 5, "{delivered} views of 60");
        assert!(delivered < 60, "nothing was lost");
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
        assert!(newest > 0);
        assert!(network.traffic().dropped > 0);
    }
} // B-a stub

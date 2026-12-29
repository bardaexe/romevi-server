// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! QUIC datagrams (RFC 9221) in three lanes. `MOTION` is players' state: a game's
//! [`crate::state::Sync`] and the server's [`crate::state::View`] in answer, in up to
//! [`MAX_PARTS`] parts. Players' body poses have a lane of their own, `BODY_POSE`
//! ([`crate::body_pose::lane`]), with the same header. `VOICE` is speech, one datagram per
//! frame each way ([`voice`]). Events and packets use the push stream (`Connection::listen`).
//!
//! A datagram is an 8-byte header and its payload:
//!
//! ```text
//! [0]    lane        0 = MOTION, 1 = BODY_POSE, 2 = VOICE (other values are dropped)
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
use crate::{Error, FRAME_LIMIT};
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};
/// The most payload bytes one datagram carries.
pub const CHUNK: usize = 1000;
/// The most datagrams one answer is split into.
pub const MAX_PARTS: u8 = 9;
/// The header's size.
pub const HEADER: usize = 8;
/// The largest datagram of the lane: what a 1200-byte QUIC packet carries.
pub const MAX_DATAGRAM: usize = HEADER + CHUNK;
/// The lane of players' state.
pub const MOTION: u8 = 0;
/// The lane of players' body poses ([`crate::body_pose::lane`]).
pub const BODY_POSE: u8 = 1;
/// The lane of speech: always one part.
pub const VOICE: u8 = 2;
const RESPONSE: u8 = 1;

/// The spacing between two syncs, however long an answer takes: what the others see of a
/// player is as fine as the samples their game sends. A server that takes more says so
/// ([`crate::features::Features::sync_every`]); a game that was told nothing keeps to this.
pub const SPACING: Duration = Duration::from_millis(50);
/// The closest spacing a server may ask for.
pub const CLOSEST_SPACING: Duration = Duration::from_millis(16);
/// The spacing while the server is not heard.
const MAX_SPACING: Duration = Duration::from_millis(500);
/// How much before it is due a sync may go: a game's timers are not finer.
const SLACK: Duration = Duration::from_millis(20);
/// How much before it is due the server takes one: what a line may bunch together.
pub const TAKEN_EARLY: Duration = Duration::from_millis(150);
/// Heard nothing for longer than this, the game sends at the slowest pace.
const SILENCE: Duration = Duration::from_millis(500);
/// How long a sync waits for its answer.
const ANSWER_WAIT: Duration = Duration::from_secs(3);
/// How long the parts of an answer are kept waiting for the rest.
const PARTIAL_LIFETIME: Duration = Duration::from_secs(1);
/// The most answers put together at once.
const MAX_PARTIAL: usize = 16;
/// The most whole answers kept until taken.
const MAX_READY: usize = 64;

/// One datagram of the lane.
#[derive(Debug, PartialEq, Eq)]
pub struct Packet<'a> {
    pub lane: u8,
    /// An answer, server to game.
    pub response: bool,
    /// From 1; an answer carries the number of the sync it answers.
    pub sequence: u32,
    pub part: u8,
    pub count: u8,
    pub payload: &'a [u8],
}

impl Packet<'_> {
    fn well_formed(&self) -> bool {
        let lane = match self.lane {
            MOTION | BODY_POSE => true,
            VOICE => self.count == 1,
            _ => false,
        };
        lane && self.sequence != 0
            && (1..=MAX_PARTS).contains(&self.count)
            && self.part < self.count
            && self.payload.len() <= CHUNK
    }
}

/// The bytes of a datagram: the header, then the payload.
pub fn encode(packet: &Packet<'_>) -> Result<Vec<u8>, Error> {
    if !packet.well_formed() {
        return Err(Error::BadFrame);
    }
    let mut bytes = Vec::with_capacity(HEADER + packet.payload.len());
    put(packet, &mut bytes);
    Ok(bytes)
}

/// Append a well-formed `packet`'s bytes to `bytes`: the header, then the payload.
fn put(packet: &Packet<'_>, bytes: &mut Vec<u8>) {
    bytes.push(packet.lane);
    bytes.push(if packet.response { RESPONSE } else { 0 });
    bytes.extend_from_slice(&packet.sequence.to_le_bytes());
    bytes.push(packet.part);
    bytes.push(packet.count);
    bytes.extend_from_slice(packet.payload);
}

/// The datagrams of one answer, written one after another into a buffer kept from answer to
/// answer: once it has grown to the largest answer, writing one allocates nothing.
#[derive(Debug, Default)]
pub struct Answer {
    bytes: Vec<u8>,
    /// Where each datagram ends in `bytes`.
    ends: Vec<usize>,
}

impl Answer {
    /// Write `payload` as the answer to sync `sequence` on `lane`, in parts of at most [`CHUNK`]
    /// bytes (an empty payload as one empty part), in place of what was written before. A
    /// payload of more than [`MAX_PARTS`] parts is refused, and nothing is left written.
    pub fn write(&mut self, lane: u8, sequence: u32, payload: &[u8]) -> Result<(), Error> {
        self.bytes.clear();
        self.ends.clear();
        let parts = payload.len().div_ceil(CHUNK).max(1);
        let count = u8::try_from(parts).unwrap_or(u8::MAX);
        for part in 0..parts {
            let start = (part * CHUNK).min(payload.len());
            let end = (start + CHUNK).min(payload.len());
            let packet = Packet {
                lane,
                response: true,
                sequence,
                part: u8::try_from(part).unwrap_or(u8::MAX),
                count,
                payload: &payload[start..end],
            };
            if !packet.well_formed() {
                self.bytes.clear();
                self.ends.clear();
                return Err(Error::BadFrame);
            }
            put(&packet, &mut self.bytes);
            self.ends.push(self.bytes.len());
        }
        Ok(())
    }

    /// The datagrams written, in order.
    pub fn parts(&self) -> impl Iterator<Item = &[u8]> {
        let starts = std::iter::once(0).chain(self.ends.iter().copied());
        starts
            .zip(self.ends.iter().copied())
            .map(|(start, end)| &self.bytes[start..end])
    }
}

/// Read a datagram; anything out of the layout's bounds is refused.
pub fn decode(bytes: &[u8]) -> Result<Packet<'_>, Error> {
    if !(HEADER..=MAX_DATAGRAM).contains(&bytes.len()) || bytes[1] > RESPONSE {
        return Err(Error::BadFrame);
    }
    let packet = Packet {
        lane: bytes[0],
        response: bytes[1] == RESPONSE,
        sequence: u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]),
        part: bytes[6],
        count: bytes[7],
        payload: &bytes[HEADER..],
    };
    if !packet.well_formed() {
        return Err(Error::BadFrame);
    }
    Ok(packet)
}

/// The parts of one answer that arrived so far.
struct Partial {
    count: u8,
    /// When its first part arrived.
    since: Instant,
    parts: Vec<Option<Vec<u8>>>,
}

/// Answers put together from their parts. Once one is whole, nothing as old or older is ever
/// given out again, so loss, reordering and replay cannot bring back older state.
#[derive(Default)]
struct Answers {
    partial: BTreeMap<u32, Partial>,
    /// The newest answer given out whole.
    newest: Option<u32>,
}

impl Answers {
    /// Add one part; the answer's bytes once it is whole.
    fn put(&mut self, packet: &Packet<'_>, now: Instant) -> Result<Option<Vec<u8>>, Error> {
        self.partial
            .retain(|_, partial| now.saturating_duration_since(partial.since) < PARTIAL_LIFETIME);
        if self.newest.is_some_and(|newest| packet.sequence <= newest) {
            return Ok(None);
        }
        if !self.partial.contains_key(&packet.sequence) && self.partial.len() >= MAX_PARTIAL {
            self.partial.pop_first();
        }
        let partial = self
            .partial
            .entry(packet.sequence)
            .or_insert_with(|| Partial {
                count: packet.count,
                since: now,
                parts: vec![None; usize::from(packet.count)],
            });
        if partial.count != packet.count {
            return Err(Error::BadFrame);
        }
        partial.parts[usize::from(packet.part)] = Some(packet.payload.to_vec());
        if partial.parts.iter().any(Option::is_none) {
            return Ok(None);
        }
        let parts = self
            .partial
            .remove(&packet.sequence)
            .map(|partial| partial.parts)
            .unwrap_or_default();
        let length: usize = parts.iter().flatten().map(Vec::len).sum();
        if length > FRAME_LIMIT {
            return Err(Error::BadFrame);
        }
        self.newest = Some(packet.sequence);
        self.partial
            .retain(|&sequence, _| sequence > packet.sequence);
        Ok(Some(parts.into_iter().flatten().flatten().collect()))
    }
}

/// The game's side of the lane: it numbers and spaces the syncs it sends, matches the answers to
/// them, puts the answers together and keeps them until taken.
pub struct Lane {
    /// The number of the last sync sent; 0 before the first.
    sequence: u32,
    pace: Pace,
    /// The spacing while the server is heard.
    spacing: Duration,
    /// When an answer last came whole.
    heard: Instant,
    /// The syncs that went out and wait for their answer, with when they went.
    waiting: BTreeMap<u32, Instant>,
    answers: Answers,
    ready: VecDeque<Vec<u8>>,
}

impl Lane {
    pub fn new(now: Instant) -> Self {
        Self {
            sequence: 0,
            pace: Pace::new(now),
            spacing: SPACING,
            heard: now,
            waiting: BTreeMap::new(),
            answers: Answers::default(),
            ready: VecDeque::new(),
        }
    }

    /// Syncs go every `spacing` from now on, as the server said it takes them: between
    /// [`CLOSEST_SPACING`] and [`SPACING`].
    pub fn every(&mut self, spacing: Duration) {
        self.spacing = spacing.clamp(CLOSEST_SPACING, SPACING);
    }

    /// The whole answers that came, oldest first.
    pub fn take(&mut self) -> Vec<Vec<u8>> {
        self.ready.drain(..).collect()
    }

    /// A sync carrying `frame`, numbered, when the spacing allows one now.
    pub fn outgoing(
        &mut self,
        lane: u8,
        frame: &[u8],
        now: Instant,
    ) -> Result<Option<(u32, Vec<u8>)>, Error> {
        if lane != MOTION || frame.len() > CHUNK {
            return Err(Error::BadFrame);
        }
        if !self.pace.allows(now, SLACK) {
            return Ok(None);
        }
        let sequence = self.sequence.checked_add(1).ok_or(Error::BadFrame)?;
        let bytes = encode(&Packet {
            lane,
            response: false,
            sequence,
            part: 0,
            count: 1,
            payload: frame,
        })?;
        // A server that went quiet is not flooded.
        let quiet = now.saturating_duration_since(self.heard) > SILENCE;
        self.pace
            .went(now, if quiet { MAX_SPACING } else { self.spacing });
        self.sequence = sequence;
        Ok(Some((sequence, bytes)))
    }

    /// Sync `sequence` went out (`delivered`) and waits for its answer, or did not.
    pub fn sent(&mut self, lane: u8, sequence: u32, delivered: bool, now: Instant) {
        if lane == MOTION && delivered {
            self.waiting.insert(sequence, now);
        }
        self.waiting
            .retain(|_, since| now.saturating_duration_since(*since) <= ANSWER_WAIT);
    }

    /// A datagram that arrived. One that is not an answer to a sync still waiting is ignored.
    pub fn incoming(&mut self, bytes: &[u8], now: Instant) -> Result<(), Error> {
        let Ok(packet) = decode(bytes) else {
            return Ok(());
        };
        if !packet.response || packet.lane != MOTION {
            return Ok(());
        }
        if !self.waiting.contains_key(&packet.sequence) {
            return Ok(());
        }
        let Some(answer) = self.answers.put(&packet, now)? else {
            return Ok(());
        };
        self.waiting.remove(&packet.sequence);
        // A datagram another reader kept may come with an earlier arrival than the last.
        self.heard = self.heard.max(now);
        if self.ready.len() == MAX_READY {
            self.ready.pop_front();
        }
        self.ready.push_back(answer);
        Ok(())
    }
}

mod pace;
pub mod voice;
pub use pace::Pace;

#[cfg(test)]
mod tests {
    use super::*;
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
        // An unknown lane, unknown flags, sequence 0, a part past the count, too many parts.
        for bad in [
            change(0, 2),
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

    /// An answer's datagrams as the server made them before they shared one buffer (O-S8): a
    /// new datagram for each chunk. Kept to prove the bytes equal.
    fn parts_each_new(sequence: u32, view: &[u8]) -> Result<Vec<Vec<u8>>, Error> {
        let chunks: Vec<&[u8]> = if view.is_empty() {
            vec![&[]]
        } else {
            view.chunks(CHUNK).collect()
        };
        let count = u8::try_from(chunks.len()).unwrap_or(u8::MAX);
        chunks
            .into_iter()
            .enumerate()
            .map(|(index, payload)| {
                encode(&Packet {
                    lane: MOTION,
                    response: true,
                    sequence,
                    part: u8::try_from(index).unwrap_or(u8::MAX),
                    count,
                    payload,
                })
            })
            .collect()
    }

    #[test]
    fn an_answer_in_one_buffer_is_the_datagrams_made_one_by_one() {
        /// The number of the sync answered: any.
        const SEQUENCE: u32 = 0x0A0B_0C0D;
        // Past what nine parts hold, so the refusal is compared too.
        let longest = usize::from(MAX_PARTS) * CHUNK + CHUNK;
        let view: Vec<u8> = (0..longest).map(|index| index.to_le_bytes()[0]).collect();
        let mut answer = Answer::default();
        for length in 0..=longest {
            let old = parts_each_new(SEQUENCE, &view[..length]);
            let written = answer.write(MOTION, SEQUENCE, &view[..length]);
            match old {
                Ok(old) => {
                    assert!(written.is_ok(), "{length} bytes");
                    assert!(answer.parts().eq(old.iter().map(Vec::as_slice)), "{length}");
                }
                Err(_) => {
                    assert!(written.is_err(), "{length} bytes");
                    assert_eq!(answer.parts().count(), 0, "nothing left written");
                }
            }
        }
    }

    fn part(sequence: u32, part: u8, count: u8, payload: &[u8]) -> Packet<'_> {
        Packet {
            lane: MOTION,
            response: true,
            sequence,
            part,
            count,
            payload,
        }
    }

    #[test]
    fn loss_reordering_and_replay_cannot_replace_newer_complete_state() {
        let now = Instant::now();
        let mut answers = Answers::default();
        assert_eq!(answers.put(&part(1, 1, 2, b"old"), now).unwrap(), None);
        assert_eq!(answers.put(&part(2, 1, 2, b"new"), now).unwrap(), None);
        assert_eq!(
            answers.put(&part(2, 0, 2, b"the "), now).unwrap(),
            Some(b"the new".to_vec())
        );
        // The older answer completes too late, and the newer one comes again: neither is given.
        assert_eq!(answers.put(&part(1, 0, 2, b"the "), now).unwrap(), None);
        assert_eq!(answers.put(&part(2, 0, 2, b"the "), now).unwrap(), None);
        assert_eq!(answers.put(&part(2, 1, 2, b"new"), now).unwrap(), None);
    }

    #[test]
    fn parts_are_bounded_in_count_time_and_size() {
        let start = Instant::now();
        let mut answers = Answers::default();
        // A part that disagrees with the count of its answer.
        answers.put(&part(1, 0, 2, b"a"), start).unwrap();
        assert!(answers.put(&part(1, 1, 3, b"b"), start).is_err());
        // An answer left incomplete for a second is gone: its late part alone does not finish it.
        let late = start + PARTIAL_LIFETIME;
        assert_eq!(answers.put(&part(1, 1, 2, b"b"), late).unwrap(), None);
        assert_eq!(
            answers.put(&part(1, 0, 2, b"a"), late).unwrap(),
            Some(b"ab".to_vec())
        );

        // One incomplete answer more than there is room for drops the lowest.
        let mut answers = Answers::default();
        let last = 10 + MAX_PARTIAL as u32;
        for sequence in 10..=last {
            answers.put(&part(sequence, 1, 2, b"y"), start).unwrap();
        }
        let held: Vec<u32> = answers.partial.keys().copied().collect();
        assert_eq!(held, (11..=last).collect::<Vec<_>>());
        assert_eq!(
            answers.put(&part(11, 0, 2, b"x"), start).unwrap(),
            Some(b"xy".to_vec())
        );

        // Whole, but longer than a frame.
        let mut answers = Answers::default();
        let chunk = [b'v'; CHUNK];
        for index in 0..8 {
            answers.put(&part(1, index, 9, &chunk), start).unwrap();
        }
        assert!(answers.put(&part(1, 8, 9, &chunk[..200]), start).is_err());
    }

    #[test]
    fn the_lane_sends_at_one_pace_until_the_server_is_not_heard() {
        let start = Instant::now();
        let mut lane = Lane::new(start);
        assert!(lane.outgoing(BODY_POSE, b"sync", start).is_err());
        assert!(lane.outgoing(VOICE, b"sync", start).is_err());
        assert!(lane.outgoing(MOTION, &[0; CHUNK + 1], start).is_err());
        let (first, _) = lane.outgoing(MOTION, b"sync", start).unwrap().unwrap();
        lane.sent(MOTION, first, true, start);
        assert!(
            lane.outgoing(MOTION, b"sync", start + Duration::from_millis(29))
                .unwrap()
                .is_none()
        );
        // An answer after 200 ms: the next sync goes 50 ms after the last all the same.
        let heard = start + Duration::from_millis(200);
        let answer = encode(&part(first, 0, 1, b"view")).unwrap();
        lane.incoming(&answer, heard).unwrap();
        let (second, _) = lane.outgoing(MOTION, b"sync", heard).unwrap().unwrap();
        assert_eq!(second, first + 1);
        lane.sent(MOTION, second, true, heard);
        let soon = heard + Duration::from_millis(29);
        assert!(lane.outgoing(MOTION, b"sync", soon).unwrap().is_none());
        let next = heard + SPACING;
        assert!(lane.outgoing(MOTION, b"sync", next).unwrap().is_some());
        // Silence: the slowest pace.
        let quiet = heard + SILENCE + Duration::from_millis(100);
        lane.outgoing(MOTION, b"sync", quiet).unwrap().unwrap();
        let later = quiet + Duration::from_millis(479);
        assert!(lane.outgoing(MOTION, b"sync", later).unwrap().is_none());
        // A send waits at most three seconds for its answer.
        let gone = heard + ANSWER_WAIT + Duration::from_millis(1);
        lane.sent(MOTION, 99, false, gone);
        lane.incoming(&encode(&part(second, 0, 1, b"late")).unwrap(), gone)
            .unwrap();
        assert_eq!(lane.take(), vec![b"view".to_vec()]);
        assert!(lane.take().is_empty());
    }
}

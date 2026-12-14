//! Authenticated, sequenced, bounded UDP datagrams for players' state: a game's
//! [`crate::state::Sync`] and the server's [`crate::state::View`] in answer, on the `MOTION`
//! lane. Events and packets use the push stream (`Connection::listen`).
use crate::{Connection, Error};
use std::{
    collections::BTreeMap,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
pub const MTU: usize = 1200;
pub const CHUNK: usize = 1000;
pub const MAX_PARTS: u8 = 9;
const HEADER: usize = 26;
const MAC: usize = 32;
pub const MOTION: u8 = 0;
/// The lane format `DATAGRAM` answers with: 2 is binary state (protocol 14).
pub const FORMAT: &str = "2";
pub fn key(token: &str) -> [u8; 32] {
    blake3::derive_key("romevi authenticated UDP state v1", token.as_bytes())
}
pub struct Packet<'a> {
    pub lane: u8,
    pub response: bool,
    pub player: u64,
    pub sequence: u64,
    pub part: u8,
    pub count: u8,
    pub payload: &'a [u8],
}
pub fn encode(packet: &Packet<'_>, key: &[u8; 32]) -> Result<Vec<u8>, Error> {
    if packet.lane > MOTION
        || packet.player == 0
        || packet.sequence == 0
        || packet.count == 0
        || packet.count > MAX_PARTS
        || packet.part >= packet.count
        || packet.payload.len() > CHUNK
    {
        return Err(Error::BadFrame);
    }
    let mut bytes = Vec::with_capacity(HEADER + packet.payload.len() + MAC);
    bytes.extend_from_slice(b"LDG1");
    bytes.push(packet.lane);
    bytes.push(u8::from(packet.response));
    bytes.extend_from_slice(&packet.player.to_le_bytes());
    bytes.extend_from_slice(&packet.sequence.to_le_bytes());
    bytes.push(packet.part);
    bytes.push(packet.count);
    let length = u16::try_from(packet.payload.len()).map_err(|_| Error::BadFrame)?;
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(packet.payload);
    let mac = blake3::keyed_hash(key, &bytes);
    bytes.extend_from_slice(mac.as_bytes());
    Ok(bytes)
}
pub fn decode<'a>(bytes: &'a [u8], key: &[u8; 32]) -> Result<Packet<'a>, Error> {
    if bytes.len() < HEADER + MAC
        || bytes.len() > MTU
        || &bytes[..4] != b"LDG1"
        || bytes[4] > MOTION
        || bytes[5] > 1
    {
        return Err(Error::BadFrame);
    }
    let split = bytes.len() - MAC;
    let supplied: [u8; 32] = bytes[split..].try_into().map_err(|_| Error::BadFrame)?;
    if blake3::Hash::from_bytes(supplied) != blake3::keyed_hash(key, &bytes[..split]) {
        return Err(Error::Key);
    }
    let player = u64::from_le_bytes(bytes[6..14].try_into().map_err(|_| Error::BadFrame)?);
    let sequence = u64::from_le_bytes(bytes[14..22].try_into().map_err(|_| Error::BadFrame)?);
    let length = usize::from(u16::from_le_bytes(
        bytes[24..26].try_into().map_err(|_| Error::BadFrame)?,
    ));
    let packet = Packet {
        lane: bytes[4],
        response: bytes[5] != 0,
        player,
        sequence,
        part: bytes[22],
        count: bytes[23],
        payload: &bytes[HEADER..split],
    };
    if player == 0
        || sequence == 0
        || length != packet.payload.len()
        || length > CHUNK
        || packet.count == 0
        || packet.count > MAX_PARTS
        || packet.part >= packet.count
    {
        return Err(Error::BadFrame);
    }
    Ok(packet)
}
struct Partial {
    parts: Vec<Option<Vec<u8>>>,
    started: Instant,
}
#[derive(Default)]
pub struct Reassembly {
    pending: BTreeMap<(u8, u64), Partial>,
    delivered: [u64; 1],
}
impl Reassembly {
    pub fn push(
        &mut self,
        packet: &Packet<'_>,
        now: Instant,
    ) -> Result<Option<(u8, Vec<u8>)>, Error> {
        if !packet.response
            || packet.lane > MOTION
            || packet.count == 0
            || packet.count > MAX_PARTS
            || packet.part >= packet.count
        {
            return Err(Error::BadFrame);
        }
        let lane = usize::from(packet.lane);
        if packet.sequence <= self.delivered[lane] {
            return Ok(None);
        }
        self.pending.retain(|_, frame| {
            now.saturating_duration_since(frame.started) < Duration::from_secs(1)
        });
        let key = (packet.lane, packet.sequence);
        if !self.pending.contains_key(&key) && self.pending.len() >= 8 {
            if let Some(old) = self.pending.keys().next().copied() {
                self.pending.remove(&old);
            }
        }
        let frame = self.pending.entry(key).or_insert_with(|| Partial {
            parts: vec![None; usize::from(packet.count)],
            started: now,
        });
        if frame.parts.len() != usize::from(packet.count) {
            return Err(Error::BadFrame);
        }
        frame.parts[usize::from(packet.part)] = Some(packet.payload.to_vec());
        if frame.parts.iter().any(Option::is_none) {
            return Ok(None);
        }
        let bytes = frame
            .parts
            .iter()
            .flatten()
            .flat_map(|bytes| bytes.iter().copied())
            .collect::<Vec<_>>();
        if bytes.len() > crate::FRAME_LIMIT {
            self.pending.remove(&key);
            return Err(Error::BadFrame);
        }
        self.delivered[lane] = packet.sequence;
        self.pending
            .retain(|(kind, sequence), _| *kind != packet.lane || *sequence > packet.sequence);
        Ok(Some((packet.lane, bytes)))
    }
}
/// The game's side of the `MOTION` lane without its socket: numbering and spacing what it sends,
/// matching answers to what was sent, and putting multi-part answers together. [`Client`] carries
/// its datagrams over UDP.
pub(crate) struct Lane {
    key: [u8; 32],
    player: u64,
    sequence: [u64; 1],
    next: [Instant; 1],
    pending: BTreeMap<(u8, u64), Instant>,
    reassembly: Reassembly,
    /// Answers that arrived, oldest first, until taken.
    received: Vec<Vec<u8>>,
    heard: Instant,
    spacing: Duration,
}
impl Lane {
    pub(crate) fn new(player: u64, token: &str, now: Instant) -> Self {
        Self {
            key: key(token),
            player,
            sequence: [0; 1],
            next: [now; 1],
            pending: BTreeMap::new(),
            reassembly: Reassembly::default(),
            received: Vec::new(),
            heard: now,
            spacing: Duration::from_millis(50),
        }
    }
    /// The answers that arrived since the last call, oldest first.
    pub(crate) fn take(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.received)
    }
    pub(crate) fn expired(&self) -> bool {
        self.heard.elapsed() > Duration::from_secs(3)
    }
    /// The datagram that carries `frame` on `lane`, and its sequence; none while it is too
    /// soon to send again.
    pub(crate) fn outgoing(
        &mut self,
        lane: u8,
        frame: &[u8],
        now: Instant,
    ) -> Result<Option<(u64, Vec<u8>)>, Error> {
        let index = usize::from(lane);
        if index >= 1 || frame.len() > CHUNK {
            return Err(Error::BadFrame);
        }
        if now < self.next[index] {
            return Ok(None);
        }
        if self.heard.elapsed() > Duration::from_millis(500) {
            self.spacing = Duration::from_millis(500);
        }
        self.next[index] = now + self.spacing;
        self.sequence[index] = self.sequence[index].checked_add(1).ok_or(Error::BadFrame)?;
        let sequence = self.sequence[index];
        let bytes = encode(
            &Packet {
                lane,
                response: false,
                player: self.player,
                sequence,
                part: 0,
                count: 1,
                payload: frame,
            },
            &self.key,
        )?;
        Ok(Some((sequence, bytes)))
    }
    /// What became of the datagram [`Lane::outgoing`] made: `delivered` when it went out whole.
    /// Only a datagram that went out waits for its answer, and none waits longer than 3 seconds.
    pub(crate) fn sent(&mut self, lane: u8, sequence: u64, delivered: bool, now: Instant) {
        if delivered {
            self.pending.insert((lane, sequence), now);
        }
        self.pending
            .retain(|_, sent| now.saturating_duration_since(*sent) < Duration::from_secs(3));
    }
    /// A datagram that arrived. One that is not an answer to something this game sent (or not
    /// readable) is ignored; a complete answer is kept until taken.
    pub(crate) fn incoming(&mut self, bytes: &[u8], now: Instant) -> Result<(), Error> {
        let Ok(packet) = decode(bytes, &self.key) else {
            return Ok(());
        };
        if packet.player != self.player || !packet.response {
            return Ok(());
        }
        let Some(sent) = self.pending.get(&(packet.lane, packet.sequence)).copied() else {
            return Ok(());
        };
        if let Some((lane, bytes)) = self.reassembly.push(&packet, now)? {
            self.pending.remove(&(packet.lane, packet.sequence));
            self.heard = now;
            self.spacing = (now.saturating_duration_since(sent) * 2)
                .clamp(Duration::from_millis(50), Duration::from_millis(500));
            if lane != MOTION {
                return Err(Error::BadFrame);
            }
            if self.received.len() == 64 {
                self.received.remove(0);
            }
            self.received.push(bytes);
        }
        Ok(())
    }
}
/// The `MOTION` lane over a UDP socket of its own.
pub(crate) struct Client {
    socket: UdpSocket,
    lane: Lane,
}
impl Client {
    fn new(address: SocketAddr, player: u64, token: &str) -> Result<Self, Error> {
        let socket = UdpSocket::bind(if address.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })?;
        socket.connect(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            lane: Lane::new(player, token, Instant::now()),
        })
    }
    /// The answers that arrived since the last call, oldest first.
    pub fn take(&mut self) -> Vec<Vec<u8>> {
        let _ = self.receive();
        self.lane.take()
    }
    pub fn expired(&self) -> bool {
        self.lane.expired()
    }
    pub fn send(&mut self, lane: u8, frame: &[u8]) -> Result<bool, Error> {
        self.receive()?;
        let now = Instant::now();
        let Some((sequence, bytes)) = self.lane.outgoing(lane, frame, now)? else {
            return Ok(false);
        };
        let sent = match self.socket.send(&bytes) {
            Ok(sent) if sent == bytes.len() => true,
            Ok(_) => return Err(Error::BadFrame),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => false,
            Err(error) => return Err(error.into()),
        };
        self.lane.sent(lane, sequence, sent, now);
        Ok(sent)
    }
    fn receive(&mut self) -> Result<(), Error> {
        let mut bytes = [0; MTU + 1];
        let now = Instant::now();
        for _ in 0..64 {
            let size = match self.socket.recv(&mut bytes) {
                Ok(size) => size,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            };
            self.lane.incoming(&bytes[..size], now)?;
        }
        Ok(())
    }
}
impl Connection {
    pub fn enable_datagrams(&mut self) -> Result<(), Error> {
        self.wire.write("DATAGRAM")?;
        let response = self.wire.read()?;
        let mut parts = response.split_whitespace();
        match parts.next() {
            Some("ERROR") => return Err(Error::from_code(parts.next().ok_or(Error::BadFrame)?)),
            Some("DATAGRAM") => {}
            _ => return Err(Error::BadFrame),
        }
        if parts.next() != Some(FORMAT) {
            return Err(Error::Version);
        }
        let port: u16 = crate::parse_field(parts.next())?;
        if port == 0 || parts.next().is_some() {
            return Err(Error::BadFrame);
        }
        let mut address = self.address;
        address.set_port(port);
        self.datagrams = Some(Client::new(address, self.player_id.get(), &self.token)?);
        Ok(())
    }
    pub fn uses_datagrams(&self) -> bool {
        self.datagrams.is_some()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authenticates_every_header_and_payload_byte() {
        let secret = key("secret");
        let bytes = encode(
            &Packet {
                lane: MOTION,
                response: false,
                player: 1,
                sequence: 1,
                part: 0,
                count: 1,
                payload: b"POLL",
            },
            &secret,
        )
        .unwrap();
        for index in 0..bytes.len() {
            let mut changed = bytes.clone();
            changed[index] ^= 1;
            assert!(decode(&changed, &secret).is_err());
        }
        assert!(decode(&bytes, &key("wrong")).is_err());
    }
    #[test]
    fn the_lane_runs_without_a_socket() {
        let start = Instant::now();
        let mut lane = Lane::new(7, "secret", start);
        let (sequence, bytes) = lane.outgoing(MOTION, b"sync", start).unwrap().unwrap();
        let sent = decode(&bytes, &key("secret")).unwrap();
        assert_eq!(
            (sent.player, sent.sequence, sent.payload),
            (7, 1, &b"sync"[..])
        );
        // Too soon for another.
        assert!(lane.outgoing(MOTION, b"sync", start).unwrap().is_none());
        lane.sent(MOTION, sequence, true, start);
        let answer = |sequence, part, count, payload: &[u8]| {
            encode(
                &Packet {
                    lane: MOTION,
                    response: true,
                    player: 7,
                    sequence,
                    part,
                    count,
                    payload,
                },
                &key("secret"),
            )
            .unwrap()
        };
        // An answer to nothing sent, or another player's, or a forged one, is ignored.
        lane.incoming(&answer(9, 0, 1, b"stray"), start).unwrap();
        let mut forged = answer(1, 0, 1, b"view");
        forged[30] ^= 1;
        lane.incoming(&forged, start).unwrap();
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
    #[test]
    fn loss_reordering_and_replay_cannot_replace_newer_complete_state() {
        let now = Instant::now();
        let mut assembly = Reassembly::default();
        let packet = |sequence, part, payload: &'static [u8]| Packet {
            lane: MOTION,
            response: true,
            player: 1,
            sequence,
            part,
            count: 2,
            payload,
        };
        assert!(assembly.push(&packet(1, 1, b"old"), now).unwrap().is_none());
        assert!(
            assembly
                .push(&packet(2, 1, b"state"), now)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            assembly.push(&packet(2, 0, b"new "), now).unwrap(),
            Some((MOTION, b"new state".to_vec()))
        );
        assert!(
            assembly
                .push(&packet(1, 0, b"stale "), now)
                .unwrap()
                .is_none()
        );
        assert!(
            assembly
                .push(&packet(2, 0, b"new "), now)
                .unwrap()
                .is_none()
        );
    }
}

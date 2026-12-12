//! Authenticated, sequenced, bounded UDP state frames. Critical events use TCP.
use crate::{Connection, Error, Snapshot, shared_world::entities::State};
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
pub const ENTITIES: u8 = 1;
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
    if packet.lane > ENTITIES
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
        || bytes[4] > ENTITIES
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
    delivered: [u64; 2],
}
impl Reassembly {
    pub fn push(
        &mut self,
        packet: &Packet<'_>,
        now: Instant,
    ) -> Result<Option<(u8, String)>, Error> {
        if !packet.response
            || packet.lane > ENTITIES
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
        if bytes.len() > crate::FRAME_LIMIT || !bytes.is_ascii() {
            self.pending.remove(&key);
            return Err(Error::BadFrame);
        }
        let text = String::from_utf8(bytes).map_err(|_| Error::BadFrame)?;
        self.delivered[lane] = packet.sequence;
        self.pending
            .retain(|(kind, sequence), _| *kind != packet.lane || *sequence > packet.sequence);
        Ok(Some((packet.lane, text)))
    }
}
pub(crate) struct Client {
    socket: UdpSocket,
    key: [u8; 32],
    player: u64,
    sequence: [u64; 2],
    next: [Instant; 2],
    pending: BTreeMap<(u8, u64), Instant>,
    reassembly: Reassembly,
    pub snapshot: Snapshot,
    pub world: Option<State>,
    pub entity_cursor: usize,
    heard: Instant,
    spacing: Duration,
    pub reliable: Instant,
    events: Vec<crate::resource::Event>,
    wounds: Vec<crate::Wound>,
}
impl Client {
    fn new(
        address: SocketAddr,
        player: u64,
        token: &str,
        mut snapshot: Snapshot,
    ) -> Result<Self, Error> {
        let socket = UdpSocket::bind(if address.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })?;
        socket.connect(address)?;
        socket.set_nonblocking(true)?;
        let now = Instant::now();
        let events = std::mem::take(&mut snapshot.events);
        let wounds = std::mem::take(&mut snapshot.wounds);
        Ok(Self {
            socket,
            key: key(token),
            player,
            sequence: [0; 2],
            next: [now; 2],
            pending: BTreeMap::new(),
            reassembly: Reassembly::default(),
            snapshot,
            world: None,
            entity_cursor: 0,
            heard: now,
            spacing: Duration::from_millis(50),
            reliable: now,
            events,
            wounds,
        })
    }
    pub fn expired(&self) -> bool {
        self.heard.elapsed() > Duration::from_secs(3)
    }
    pub fn critical(&mut self, snapshot: &mut Snapshot) {
        snapshot.events.append(&mut self.events);
        snapshot.wounds.append(&mut self.wounds);
    }
    pub fn send(&mut self, lane: u8, frame: &str) -> Result<bool, Error> {
        self.receive()?;
        let now = Instant::now();
        let index = usize::from(lane);
        if index >= 2 || frame.len() > CHUNK {
            return Err(Error::BadFrame);
        }
        if now < self.next[index] {
            return Ok(false);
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
                payload: frame.as_bytes(),
            },
            &self.key,
        )?;
        let sent = match self.socket.send(&bytes) {
            Ok(sent) if sent == bytes.len() => {
                self.pending.insert((lane, sequence), now);
                true
            }
            Ok(_) => return Err(Error::BadFrame),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => false,
            Err(error) => return Err(error.into()),
        };
        self.pending
            .retain(|_, sent| now.saturating_duration_since(*sent) < Duration::from_secs(3));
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
            let Ok(packet) = decode(&bytes[..size], &self.key) else {
                continue;
            };
            if packet.player != self.player || !packet.response {
                continue;
            }
            let Some(sent) = self.pending.get(&(packet.lane, packet.sequence)).copied() else {
                continue;
            };
            if let Some((lane, text)) = self.reassembly.push(&packet, now)? {
                self.pending.remove(&(packet.lane, packet.sequence));
                self.heard = now;
                self.spacing = (now.saturating_duration_since(sent) * 2)
                    .clamp(Duration::from_millis(50), Duration::from_millis(500));
                match lane {
                    MOTION => {
                        let snapshot = crate::parse_snapshot(&text)?;
                        if snapshot.world_epoch > self.snapshot.world_epoch
                            || snapshot.world_epoch == self.snapshot.world_epoch
                                && snapshot.revision >= self.snapshot.revision
                        {
                            self.snapshot = snapshot;
                        }
                    }
                    ENTITIES => {
                        let payload = text.strip_prefix("WORLD ").ok_or(Error::BadFrame)?;
                        let state: State =
                            serde_json::from_slice(&crate::resource::decode(payload)?)
                                .map_err(|_| Error::BadFrame)?;
                        if state.entities.len() > crate::shared_world::entities::MAX_VISIBLE
                            || state.entities.iter().any(|entity| !entity.valid())
                        {
                            return Err(Error::BadFrame);
                        }
                        self.world = Some(state);
                    }
                    _ => return Err(Error::BadFrame),
                }
            }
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
        if parts.next() != Some("1") {
            return Err(Error::Version);
        }
        let port: u16 = crate::parse_field(parts.next())?;
        if port == 0 || parts.next().is_some() {
            return Err(Error::BadFrame);
        }
        let mut address = self.address;
        address.set_port(port);
        let snapshot = self.snapshot()?;
        self.datagrams = Some(Client::new(
            address,
            self.player_id.get(),
            &self.token,
            snapshot,
        )?);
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
            Some((MOTION, "new state".into()))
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

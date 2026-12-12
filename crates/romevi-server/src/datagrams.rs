use crate::{Requester, Server, Shared};
use romevi_session::{
    Error, PlayerId,
    datagram::{self, Packet},
};
use std::{
    net::{IpAddr, SocketAddr, UdpSocket},
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
pub(super) struct Peer {
    ip: IpAddr,
    sequence: [u64; 2],
    next: [Instant; 2],
}
impl Peer {
    pub fn new(ip: IpAddr) -> Self {
        Self {
            ip: ip.to_canonical(),
            sequence: [0; 2],
            next: [Instant::now(); 2],
        }
    }
}
#[cfg(test)]
mod tests;
impl Server {
    /// UDP is optional until the matching client is deployed. The TCP control
    /// connection remains authoritative for identity, resources and transactions.
    pub fn set_datagrams(&self, address: SocketAddr) -> std::io::Result<SocketAddr> {
        let socket = UdpSocket::bind(address)?;
        let address = socket.local_addr()?;
        socket.set_read_timeout(Some(Duration::from_millis(100)))?;
        self.shared
            .datagram_port
            .set(address.port())
            .map_err(|_| std::io::Error::other("UDP already configured"))?;
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-udp-state".into())
            .spawn(move || {
                let mut buffer = [0; datagram::MTU + 1];
                loop {
                    if weak.strong_count() == 0 {
                        break;
                    }
                    match socket.recv_from(&mut buffer) {
                        Ok((length, peer)) => {
                            let Some(server) = weak.upgrade() else {
                                break;
                            };
                            if let Ok(frames) =
                                server.datagram_answer(peer, &buffer[..length], Instant::now())
                            {
                                for frame in frames {
                                    if let Err(error) = socket.send_to(&frame, peer) {
                                        debug!("server", "a UDP send failed: {error}");
                                        break;
                                    }
                                }
                            }
                        }
                        Err(error)
                            if matches!(
                                error.kind(),
                                std::io::ErrorKind::WouldBlock
                                    | std::io::ErrorKind::TimedOut
                                    | std::io::ErrorKind::Interrupted
                            ) => {}
                        Err(error) => {
                            error!("server", "the UDP listener stopped: {error}");
                            break;
                        }
                    }
                }
            })?;
        Ok(address)
    }
}
impl Shared {
    fn datagram_answer(
        &self,
        source: SocketAddr,
        bytes: &[u8],
        now: Instant,
    ) -> Result<Vec<Vec<u8>>, Error> {
        if bytes.len() < 58 || bytes.len() > datagram::MTU {
            return Err(Error::BadFrame);
        }
        let id = PlayerId::new(u64::from_le_bytes(
            bytes[6..14].try_into().map_err(|_| Error::BadFrame)?,
        ));
        let (member, key, lane, sequence, payload) = {
            let mut lobby = self.lobby.lock().map_err(|_| Error::BadFrame)?;
            lobby.players.get(&id).ok_or(Error::Key)?;
            let seat = lobby.seats.get_mut(&id).ok_or(Error::Key)?;
            if seat.left.is_some() || seat.connection == 0 {
                return Err(Error::Key);
            }
            if self.require_launcher.load(Ordering::Acquire)
                && !seat
                    .launcher
                    .as_deref()
                    .is_some_and(|lease| self.launchers.valid(lease, seat.profile))
            {
                return Err(Error::Launcher);
            }
            let peer = seat.datagram.as_mut().ok_or(Error::Key)?;
            if peer.ip != source.ip().to_canonical() {
                return Err(Error::Key);
            }
            let key = datagram::key(&seat.token);
            let packet = datagram::decode(bytes, &key)?;
            if packet.response || packet.count != 1 || packet.part != 0 || packet.player != id.get()
            {
                return Err(Error::BadFrame);
            }
            let lane = usize::from(packet.lane);
            if packet.sequence <= peer.sequence[lane] || now < peer.next[lane] {
                return Err(Error::Rate);
            }
            let payload = std::str::from_utf8(packet.payload).map_err(|_| Error::BadFrame)?;
            let command = payload.split_whitespace().next();
            if (packet.lane == datagram::MOTION && !matches!(command, Some("SYNC" | "POLL")))
                || (packet.lane == datagram::ENTITIES && command != Some("WORLD"))
            {
                return Err(Error::BadFrame);
            }
            peer.sequence[lane] = packet.sequence;
            peer.next[lane] = now + Duration::from_millis(50);
            (
                Requester {
                    id,
                    connection: seat.connection,
                },
                key,
                packet.lane,
                packet.sequence,
                payload.to_owned(),
            )
        };
        let response = self.request_for(&member, &payload, true)?;
        if response.len() > romevi_session::FRAME_LIMIT {
            return Err(Error::BadFrame);
        }
        let count =
            u8::try_from(response.len().div_ceil(datagram::CHUNK)).map_err(|_| Error::BadFrame)?;
        response
            .as_bytes()
            .chunks(datagram::CHUNK)
            .enumerate()
            .map(|(index, payload)| {
                datagram::encode(
                    &Packet {
                        lane,
                        response: true,
                        player: id.get(),
                        sequence,
                        part: u8::try_from(index).map_err(|_| Error::BadFrame)?,
                        count,
                        payload,
                    },
                    &key,
                )
            })
            .collect()
    }
}

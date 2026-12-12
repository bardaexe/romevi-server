//! The push stream (protocol 12): what the server sends a player on its own (resource events,
//! packets for its pages and its natives), as soon as the server has it, on a connection of its
//! own beside the request/answer one. Nothing is polled for.
use crate::{CONNECT_TIMEOUT, Error, VERSION, Wire, packet, parse_field, resource};
use std::{
    net::{Shutdown, SocketAddr, TcpStream},
    sync::mpsc,
    time::Duration,
};

/// How often the server writes `PING` on a stream with nothing else to send. A stream silent for
/// longer than a frame may take (5 seconds) is taken as lost.
pub const PING_EVERY: Duration = Duration::from_secs(2);
/// The most events one `EVENTS` frame carries (the frame's size bounds them too).
pub const MAX_EVENTS: usize = 64;

/// What came over the push stream.
#[derive(Debug)]
pub enum Pushed {
    /// Resource events for this player, oldest first.
    Events(Vec<resource::Event>),
    /// Packets for this player's game, oldest first.
    Packets(Vec<packet::ToClient>),
    /// The stream ended, and why; nothing comes after this.
    Closed(Error),
}

/// The receiving end of a push stream. Dropping it closes the stream.
pub struct Listener {
    pushed: mpsc::Receiver<Pushed>,
    socket: TcpStream,
}

impl Listener {
    pub(crate) fn open(address: SocketAddr, token: &str) -> Result<Self, Error> {
        let socket = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?;
        let mut wire = Wire::new(socket.try_clone()?)?;
        wire.write(&format!("LISTEN {VERSION} {token}"))?;
        match wire.read()?.as_str() {
            "LISTENING" => {}
            reply => {
                return Err(reply
                    .strip_prefix("ERROR ")
                    .map_or(Error::BadFrame, Error::from_code));
            }
        }
        let (send, pushed) = mpsc::channel();
        std::thread::Builder::new()
            .name("romevi-push".into())
            .spawn(move || {
                let error = loop {
                    match read(&mut wire) {
                        Ok(Some(item)) => {
                            if send.send(item).is_err() {
                                return;
                            }
                        }
                        Ok(None) => {}
                        Err(error) => break error,
                    }
                };
                let _ = send.send(Pushed::Closed(error));
            })?;
        Ok(Self { pushed, socket })
    }

    /// The next thing pushed, waiting at most `timeout` for it.
    pub fn wait(&self, timeout: Duration) -> Option<Pushed> {
        self.pushed.recv_timeout(timeout).ok()
    }

    /// The next thing pushed, if one waits.
    pub fn take(&self) -> Option<Pushed> {
        self.pushed.try_recv().ok()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

/// One frame of the stream: `None` for a `PING`.
fn read(wire: &mut Wire) -> Result<Option<Pushed>, Error> {
    let frame = wire.read()?;
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("PING") if fields.next().is_none() => Ok(None),
        Some("EVENTS") => {
            let events = fields
                .map(resource::Event::parse)
                .collect::<Result<Vec<_>, _>>()?;
            if events.is_empty() || events.len() > MAX_EVENTS {
                return Err(Error::BadFrame);
            }
            Ok(Some(Pushed::Events(events)))
        }
        Some("DATA") => {
            let length: usize = parse_field(fields.next())?;
            if fields.next().is_some() || length == 0 || length > packet::MAX_PACKET {
                return Err(Error::BadFrame);
            }
            let bytes = wire.read_bytes(length)?;
            let packets = packet::lines(&bytes)
                .map(packet::ToClient::decode)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Some(Pushed::Packets(packets)))
        }
        Some("ERROR") => Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
        _ => Err(Error::BadFrame),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_server_pushes_arrives_in_order_until_the_stream_ends() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let event = resource::Event::new("pong", vec![7.into()]).unwrap();
        let token = event.token().unwrap();
        let packet = packet::ToClient::NuiMessage {
            resource: "hud".into(),
            data: serde_json::json!({"show": true}),
        }
        .encode()
        .unwrap();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::new(server.accept().unwrap().0).unwrap();
            assert_eq!(wire.read().unwrap(), format!("LISTEN {VERSION} t0ken"));
            wire.write("LISTENING").unwrap();
            wire.write(&format!("EVENTS {token} {token}")).unwrap();
            wire.write("PING").unwrap();
            wire.write_with_bytes(&format!("DATA {}", packet.len()), &packet)
                .unwrap();
            wire.write("ERROR kicked").unwrap();
        });
        let listener = Listener::open(address, "t0ken").unwrap();
        let second = Duration::from_secs(5);
        match listener.wait(second) {
            Some(Pushed::Events(events)) => assert_eq!(events, vec![event.clone(), event]),
            other => panic!("{other:?}"),
        }
        match listener.wait(second) {
            Some(Pushed::Packets(packets)) => assert_eq!(packets.len(), 1),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            listener.wait(second),
            Some(Pushed::Closed(Error::Kicked))
        ));
        side.join().unwrap();
    }

    #[test]
    fn a_refused_stream_says_why() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::new(server.accept().unwrap().0).unwrap();
            wire.read().unwrap();
            wire.write("ERROR key").unwrap();
        });
        assert!(matches!(Listener::open(address, "t0ken"), Err(Error::Key)));
        side.join().unwrap();
    }
}

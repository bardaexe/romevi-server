//! The push stream (protocol 12): what the server sends a player on its own (resource events,
//! packets for its pages and its natives), as soon as the server has it, on a connection of its
//! own beside the request/answer one. Nothing is polled for.
use crate::{CONNECT_TIMEOUT, Duplex, Error, VERSION, Wire, packet, parse_field, resource};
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
    /// Ends the stream, so its reader stops and the server sees it closed.
    close: Option<Box<dyn FnOnce() + Send>>,
}

impl Listener {
    pub(crate) fn open(address: SocketAddr, token: &str) -> Result<Self, Error> {
        let socket = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?;
        let handle = socket.try_clone()?;
        let wire = Wire::new(socket)?;
        Self::over(wire, token, move || {
            let _ = handle.shutdown(Shutdown::Both);
        })
    }

    /// Ask for the push stream on `wire` (`LISTEN` with the seat's `token`) and read it on a
    /// thread of its own until it ends. `close` ends the stream from outside: it is called when
    /// the listener is dropped, and must make a read waiting on `wire` return.
    pub fn over<S: Duplex + Send + 'static>(
        mut wire: Wire<S>,
        token: &str,
        close: impl FnOnce() + Send + 'static,
    ) -> Result<Self, Error> {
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
        Ok(Self {
            pushed,
            close: Some(Box::new(close)),
        })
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
        if let Some(close) = self.close.take() {
            close();
        }
    }
}

/// One frame of the stream: `None` for a `PING`.
fn read<S: Duplex>(wire: &mut Wire<S>) -> Result<Option<Pushed>, Error> {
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

    #[test]
    fn a_push_stream_runs_over_any_byte_stream_and_dropping_it_closes_it() {
        let (ours, theirs) = crate::memory::pipe();
        let close = ours.closer();
        let packet = packet::ToClient::NuiMessage {
            resource: "hud".into(),
            data: serde_json::json!({"show": true}),
        }
        .encode()
        .unwrap();
        let (said, heard) = mpsc::channel();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            assert_eq!(wire.read().unwrap(), format!("LISTEN {VERSION} t0ken"));
            wire.write("LISTENING").unwrap();
            wire.write("PING").unwrap();
            wire.write_with_bytes(&format!("DATA {}", packet.len()), &packet)
                .unwrap();
            // Until the listener is dropped, which ends the stream.
            heard.recv().unwrap();
            assert!(matches!(
                wire.read(),
                Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof
            ));
        });
        let listener = Listener::over(Wire::over(ours).unwrap(), "t0ken", close).unwrap();
        match listener.wait(Duration::from_secs(5)) {
            Some(Pushed::Packets(packets)) => assert_eq!(packets.len(), 1),
            other => panic!("{other:?}"),
        }
        drop(listener);
        said.send(()).unwrap();
        side.join().unwrap();
    }

    #[test]
    fn a_push_stream_refused_over_any_byte_stream_says_why() {
        let (ours, theirs) = crate::memory::pipe();
        let close = ours.closer();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            wire.read().unwrap();
            wire.write("ERROR version").unwrap();
        });
        assert!(matches!(
            Listener::over(Wire::over(ours).unwrap(), "t0ken", close),
            Err(Error::Version)
        ));
        side.join().unwrap();
    }
}

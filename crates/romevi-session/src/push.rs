// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The push stream: what the server sends a player on its own (resource events, packets for
//! its pages and its natives), as soon as the server has it, on a stream of its own beside the
//! request/answer one, on the same connection. Nothing is polled for.
use crate::{
    CONNECT_TIMEOUT, Duplex, Error, VERSION, Wire, error::transport, packet, parse_field, resource,
};
use std::{
    io,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

/// How often the server checks that the seat a push stream serves is still held by its
/// connection, when it has had nothing to send. (Whether the game is still there is the
/// transport's to say: the connection's keep-alive and idle timeout.)
pub const SEAT_CHECK_EVERY: Duration = Duration::from_secs(2);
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

/// A QUIC stream its reader and the listener's closer share.
struct Shared(Arc<romevi_quic::Stream>);

impl io::Read for Shared {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        io::Read::read(&mut &*self.0, buffer).map_err(transport)
    }
}

impl io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        io::Write::write(&mut &*self.0, bytes).map_err(transport)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Duplex for Shared {
    fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_read_timeout(timeout);
        Ok(())
    }
    fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_write_timeout(timeout);
        Ok(())
    }
}

impl Listener {
    /// A new stream on the game's connection, asking for its seat's pushes.
    pub(crate) fn open(connection: &romevi_quic::Connection) -> Result<Self, Error> {
        let stream = Arc::new(
            connection
                .open_bi(Some(Instant::now() + CONNECT_TIMEOUT))
                .map_err(transport)?,
        );
        let closer = Arc::clone(&stream);
        Self::over(Wire::over(Shared(stream))?, move || closer.stop(0))
    }

    /// Ask for the push stream on `wire` (`LISTEN`: the seat is the one its connection holds)
    /// and read it on a thread of its own until it ends. `close` ends the stream from outside:
    /// it is called when the listener is dropped, and must make a read waiting on `wire` return.
    pub fn over<S: Duplex + Send + 'static>(
        mut wire: Wire<S>,
        close: impl FnOnce() + Send + 'static,
    ) -> Result<Self, Error> {
        wire.write(&format!("LISTEN {VERSION}"))?;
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
                        Ok(item) => {
                            if send.send(item).is_err() {
                                return;
                            }
                        }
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

/// One frame of the stream, waited for as long as it takes.
fn read<S: Duplex>(wire: &mut Wire<S>) -> Result<Pushed, Error> {
    let frame = wire.read_next()?;
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("EVENTS") => {
            let events = fields
                .map(resource::Event::parse)
                .collect::<Result<Vec<_>, _>>()?;
            if events.is_empty() || events.len() > MAX_EVENTS {
                return Err(Error::BadFrame);
            }
            Ok(Pushed::Events(events))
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
            Ok(Pushed::Packets(packets))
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
        let (ours, theirs) = crate::memory::pipe();
        let close = ours.closer();
        let event = resource::Event::new("pong", vec![7.into()]).unwrap();
        let token = event.token().unwrap();
        let packet = packet::ToClient::NuiMessage {
            resource: "hud".into(),
            data: serde_json::json!({"show": true}),
        }
        .encode()
        .unwrap();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            assert_eq!(wire.read().unwrap(), format!("LISTEN {VERSION}"));
            wire.write("LISTENING").unwrap();
            wire.write(&format!("EVENTS {token} {token}")).unwrap();
            wire.write_with_bytes(&format!("DATA {}", packet.len()), &packet)
                .unwrap();
            wire.write("ERROR kicked").unwrap();
        });
        let listener = Listener::over(Wire::over(ours).unwrap(), close).unwrap();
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
    fn a_quiet_stream_stays_open_and_a_ping_is_not_a_frame_any_more() {
        let (ours, theirs) = crate::memory::pipe();
        let close = ours.closer();
        let (said, heard) = mpsc::channel();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            wire.read().unwrap();
            wire.write("LISTENING").unwrap();
            // Longer than a frame may take: nothing is pushed, and the stream stays.
            heard.recv().unwrap();
            wire.write("PING").unwrap();
            wire
        });
        let listener = Listener::over(Wire::over(ours).unwrap(), close).unwrap();
        assert!(listener.wait(Duration::from_millis(5500)).is_none());
        said.send(()).unwrap();
        assert!(matches!(
            listener.wait(Duration::from_secs(5)),
            Some(Pushed::Closed(Error::BadFrame))
        ));
        drop(side.join().unwrap());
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
            assert_eq!(wire.read().unwrap(), format!("LISTEN {VERSION}"));
            wire.write("LISTENING").unwrap();
            wire.write_with_bytes(&format!("DATA {}", packet.len()), &packet)
                .unwrap();
            // Until the listener is dropped, which ends the stream.
            heard.recv().unwrap();
            assert!(matches!(
                wire.read(),
                Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::UnexpectedEof
            ));
        });
        let listener = Listener::over(Wire::over(ours).unwrap(), close).unwrap();
        match listener.wait(Duration::from_secs(5)) {
            Some(Pushed::Packets(packets)) => assert_eq!(packets.len(), 1),
            other => panic!("{other:?}"),
        }
        drop(listener);
        said.send(()).unwrap();
        side.join().unwrap();
    }

    #[test]
    fn a_refused_push_stream_says_why() {
        let (ours, theirs) = crate::memory::pipe();
        let close = ours.closer();
        let side = std::thread::spawn(move || {
            let mut wire = Wire::over(theirs).unwrap();
            wire.read().unwrap();
            wire.write("ERROR key").unwrap();
        });
        assert!(matches!(
            Listener::over(Wire::over(ours).unwrap(), close),
            Err(Error::Key)
        ));
        side.join().unwrap();
    }
}

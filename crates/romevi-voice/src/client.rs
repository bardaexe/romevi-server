//! Dedicated voice socket, attached to an existing session without taking another seat.
use crate::{
    VoiceError,
    packet::{Packet, Received, parse_reply},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

pub struct VoiceIdentity {
    pub version: String,
    pub token: String,
}
/// A voice channel over a byte stream: a TCP connection of its own ([`Client::attach`]), or
/// any other stream both ways ([`Client::attach_over`]).
pub struct Client<S = TcpStream> {
    socket: BufReader<S>,
    pub player: u64,
}

impl Client<TcpStream> {
    pub fn attach(address: SocketAddr, identity: VoiceIdentity) -> Result<Self, VoiceError> {
        check(&identity)?;
        let socket = TcpStream::connect_timeout(&address, Duration::from_secs(3))?;
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
        socket.set_nodelay(true)?;
        Self::handshake(socket, &identity)
    }
}

/// A version of digits and a token of 16 to 64 letters, digits, hyphens or underscores.
fn check(identity: &VoiceIdentity) -> Result<(), VoiceError> {
    if identity.version.is_empty()
        || identity.version.len() > 8
        || !identity.version.bytes().all(|c| c.is_ascii_digit())
        || identity.token.len() < 16
        || identity.token.len() > 64
        || !identity
            .token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(VoiceError::Authentication);
    }
    Ok(())
}

impl<S: Read + Write> Client<S> {
    /// Attach over `stream`, which already reaches the server. How long a read or a write may
    /// wait is the stream's own.
    pub fn attach_over(stream: S, identity: VoiceIdentity) -> Result<Self, VoiceError> {
        check(&identity)?;
        Self::handshake(stream, &identity)
    }

    fn handshake(stream: S, identity: &VoiceIdentity) -> Result<Self, VoiceError> {
        let mut client = Self {
            socket: BufReader::new(stream),
            player: 0,
        };
        client.write(&format!(
            "VOICEJOIN {} {}",
            identity.version, identity.token
        ))?;
        let reply = client.read()?;
        let mut fields = reply.split_whitespace();
        match fields.next() {
            Some("VOICEJOINED") => {}
            Some("ERROR") => {
                return Err(match fields.next() {
                    Some("version" | "frame") => VoiceError::Protocol,
                    _ => VoiceError::Authentication,
                });
            }
            _ => return Err(VoiceError::Protocol),
        }
        client.player = fields
            .next()
            .ok_or(VoiceError::Frame)?
            .parse()
            .map_err(|_| VoiceError::Frame)?;
        if client.player == 0 || fields.next().is_some() {
            return Err(VoiceError::Frame);
        }
        Ok(client)
    }

    pub fn exchange(&mut self, packet: Option<&Packet>) -> Result<Vec<Received>, VoiceError> {
        self.write(&packet.map_or_else(|| "VOICES".into(), Packet::request))?;
        parse_reply(&self.read()?)
    }

    fn write(&mut self, frame: &str) -> Result<(), VoiceError> {
        if frame.len() > 8192 || frame.bytes().any(|b| matches!(b, b'\r' | b'\n')) {
            return Err(VoiceError::Frame);
        }
        self.socket.get_mut().write_all(frame.as_bytes())?;
        self.socket.get_mut().write_all(b"\n")?;
        Ok(())
    }

    fn read(&mut self) -> Result<String, VoiceError> {
        let mut bytes = Vec::new();
        self.socket
            .by_ref()
            .take(8194)
            .read_until(b'\n', &mut bytes)?;
        if bytes.len() > 8193 || bytes.last() != Some(&b'\n') {
            return Err(VoiceError::Frame);
        }
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        if !bytes.is_ascii() {
            return Err(VoiceError::Frame);
        }
        String::from_utf8(bytes).map_err(|_| VoiceError::Frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn position_gap_does_not_close_the_authenticated_voice_socket() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut socket = BufReader::new(socket);
            for (expected, reply) in [
                ("VOICEJOIN 11 abcdef0123456789", "VOICEJOINED 1\n"),
                ("VOICES", "ERROR voice-position\n"),
                ("VOICES", "VOICES 0\n"),
            ] {
                let mut line = String::new();
                socket.read_line(&mut line).unwrap();
                assert_eq!(line.trim_end(), expected);
                socket.get_mut().write_all(reply.as_bytes()).unwrap();
            }
        });
        let mut client = Client::attach(
            address,
            VoiceIdentity {
                version: "11".into(),
                token: "abcdef0123456789".into(),
            },
        )
        .unwrap();
        assert!(matches!(client.exchange(None), Err(VoiceError::Position)));
        assert!(client.exchange(None).unwrap().is_empty());
        server.join().unwrap();
    }
}

//! Dedicated voice socket, attached to an existing session without taking another seat.
use std::{io::{BufRead, BufReader, Read, Write}, net::{SocketAddr, TcpStream}, time::Duration};
use crate::{VoiceError, packet::{Packet, Received, parse_reply}};

pub struct VoiceIdentity { pub version: String, pub token: String }
pub struct Client { socket: BufReader<TcpStream>, pub player: u64 }

impl Client {
    pub fn attach(address: SocketAddr, identity: VoiceIdentity) -> Result<Self, VoiceError> {
        if identity.version.is_empty() || identity.version.len() > 8 || !identity.version.bytes().all(|c| c.is_ascii_digit())
            || identity.token.len() < 16 || identity.token.len() > 64 || !identity.token.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c,b'-'|b'_'))
        { return Err(VoiceError::Authentication); }
        let socket = TcpStream::connect_timeout(&address, Duration::from_secs(3))?;
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
        socket.set_nodelay(true)?;
        let mut client = Self { socket: BufReader::new(socket), player: 0 };
        client.write(&format!("VOICEJOIN {} {}",identity.version,identity.token))?;
        let reply = client.read()?;
        let mut fields = reply.split_whitespace();
        match fields.next() {
            Some("VOICEJOINED") => {},
            Some("ERROR") => return Err(match fields.next() { Some("version"|"frame") => VoiceError::Protocol, _ => VoiceError::Authentication }),
            _ => return Err(VoiceError::Protocol),
        }
        client.player = fields.next().ok_or(VoiceError::Frame)?.parse().map_err(|_| VoiceError::Frame)?;
        if client.player == 0 || fields.next().is_some() { return Err(VoiceError::Frame); }
        Ok(client)
    }

    pub fn exchange(&mut self, packet: Option<&Packet>) -> Result<Vec<Received>, VoiceError> {
        self.write(&packet.map_or_else(|| "VOICES".into(), Packet::request))?;
        parse_reply(&self.read()?)
    }

    fn write(&mut self, frame: &str) -> Result<(), VoiceError> {
        if frame.len() > 8192 || frame.bytes().any(|b| matches!(b,b'\r'|b'\n')) { return Err(VoiceError::Frame); }
        self.socket.get_mut().write_all(frame.as_bytes())?;
        self.socket.get_mut().write_all(b"\n")?;
        Ok(())
    }

    fn read(&mut self) -> Result<String, VoiceError> {
        let mut bytes = Vec::new();
        self.socket.by_ref().take(8194).read_until(b'\n', &mut bytes)?;
        if bytes.len() > 8193 || bytes.last() != Some(&b'\n') { return Err(VoiceError::Frame); }
        bytes.pop();
        if bytes.last() == Some(&b'\r') { bytes.pop(); }
        if !bytes.is_ascii() { return Err(VoiceError::Frame); }
        String::from_utf8(bytes).map_err(|_| VoiceError::Frame)
    }
}

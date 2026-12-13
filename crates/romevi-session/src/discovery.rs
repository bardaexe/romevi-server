//! Public metadata only. Discovery never sends a key, ticket or player roster.
use crate::{Error, MODE, PLAYER_CEILING};
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};
pub const PAGE: usize = 16;
pub const MAX_SERVERS: usize = 256;
const TIMEOUT: Duration = Duration::from_secs(2);
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Info {
    pub name: String,
    pub protocol: String,
    pub mode: String,
    pub players: usize,
    pub capacity: usize,
    pub password: bool,
    pub sign_in: bool,
    pub launcher: bool,
    pub public_key: Option<String>,
}
impl Info {
    pub fn valid(&self) -> bool {
        !self.name.is_empty()
            && self.name.chars().count() <= 64
            && !self.name.chars().any(char::is_control)
            && !self.protocol.is_empty()
            && self.protocol.len() <= 8
            && self.protocol.bytes().all(|b| b.is_ascii_digit())
            && self.mode == MODE
            && (2..=PLAYER_CEILING).contains(&self.capacity)
            && self.players <= self.capacity
            && (!self.sign_in
                || self.public_key.as_ref().is_some_and(|key| {
                    key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit())
                }))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub address: SocketAddr,
    pub info: Info,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub servers: Vec<Entry>,
    pub next: Option<SocketAddr>,
}
pub fn encode<T: Serialize>(value: &T) -> Result<String, Error> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::BadFrame)?;
    let text = STANDARD_NO_PAD.encode(bytes);
    if text.len() > crate::FRAME_LIMIT - 32 {
        return Err(Error::BadFrame);
    }
    Ok(text)
}
pub fn decode<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, Error> {
    if value.len() > crate::FRAME_LIMIT {
        return Err(Error::BadFrame);
    }
    let bytes = STANDARD_NO_PAD.decode(value).map_err(|_| Error::BadFrame)?;
    serde_json::from_slice(&bytes).map_err(|_| Error::BadFrame)
}
/// A bounded one-shot query with a total deadline, including slow responses.
pub fn exchange(address: SocketAddr, line: &str) -> Result<String, Error> {
    if line.len() > crate::FRAME_LIMIT || !line.is_ascii() || line.contains(['\n', '\r']) {
        return Err(Error::BadFrame);
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut socket = TcpStream::connect_timeout(&address, TIMEOUT)?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    writeln!(socket, "{line}")?;
    let mut result = Vec::new();
    let mut buffer = [0; 512];
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut))?;
        socket.set_read_timeout(Some(remaining))?;
        let count = socket.read(&mut buffer)?;
        if count == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        let chunk = &buffer[..count];
        let end = chunk.iter().position(|byte| *byte == b'\n');
        let chunk = &chunk[..end.unwrap_or(count)];
        if !chunk.is_ascii() || chunk.len() > crate::FRAME_LIMIT.saturating_sub(result.len()) {
            return Err(Error::BadFrame);
        }
        result.extend_from_slice(chunk);
        if end.is_some() {
            return String::from_utf8(result).map_err(|_| Error::BadFrame);
        }
    }
}
pub fn query(address: SocketAddr) -> Result<Info, Error> {
    let answer = exchange(address, "PUBLIC 1")?;
    let info: Info = decode(answer.strip_prefix("SERVER 1 ").ok_or(Error::BadFrame)?)?;
    if !info.valid() {
        return Err(Error::BadFrame);
    }
    Ok(info)
}
pub fn browse(address: SocketAddr) -> Result<Vec<Entry>, Error> {
    let mut servers = Vec::new();
    let mut cursor = None;
    loop {
        let answer = exchange(
            address,
            &format!(
                "BROWSE 1 {}",
                cursor.map_or_else(|| "-".into(), |address: SocketAddr| address.to_string())
            ),
        )?;
        let page: Page = decode(answer.strip_prefix("SERVERS 1 ").ok_or(Error::BadFrame)?)?;
        if page.servers.len() > PAGE
            || page.servers.iter().any(|entry| {
                !entry.info.valid()
                    || entry.address.port() == 0
                    || entry.address.ip().is_unspecified()
                    || entry.address.ip().is_multicast()
                    || cursor.is_some_and(|last| entry.address <= last)
            })
            || page
                .servers
                .windows(2)
                .any(|pair| pair[0].address >= pair[1].address)
        {
            return Err(Error::BadFrame);
        }
        if page.next.is_some()
            && (page.servers.is_empty()
                || page.next != page.servers.last().map(|entry| entry.address))
        {
            return Err(Error::BadFrame);
        }
        servers.extend(page.servers);
        if servers.len() > MAX_SERVERS {
            return Err(Error::BadFrame);
        }
        let Some(next) = page.next else {
            return Ok(servers);
        };
        if cursor.is_some_and(|last| next <= last) {
            return Err(Error::BadFrame);
        }
        cursor = Some(next);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_is_bounded_and_contains_no_session_secrets() {
        let info = Info {
            name: "Community №1".into(),
            protocol: crate::VERSION.into(),
            mode: "free-roam".into(),
            players: 2,
            capacity: 8,
            password: true,
            sign_in: true,
            launcher: true,
            public_key: Some("a".repeat(64)),
        };
        let encoded = encode(&info).unwrap();
        assert!(encoded.is_ascii());
        assert_eq!(decode::<Info>(&encoded).unwrap(), info);
        let mut invalid = info.clone();
        invalid.players = 9;
        assert!(!invalid.valid());
        invalid = info;
        invalid.name = "x\nspoof".into();
        assert!(!invalid.valid());
        assert!(decode::<Info>(&encode(&serde_json::json!({"key":"secret"})).unwrap()).is_err());
    }
}

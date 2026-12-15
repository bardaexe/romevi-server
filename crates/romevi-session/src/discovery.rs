// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Public metadata only (`PUBLIC 1`, answered `SERVER 1 <base64 JSON>`). Discovery never sends
//! a key, ticket or player roster. The server's key is not in it: a key learned from the server
//! itself proves nothing (the portal vouches for it).
use crate::{Error, MODE, PLAYER_CEILING};
use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use romevi_quic::Trust;
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
/// How long [`exchange`] may take, connecting included.
pub const TIMEOUT: Duration = Duration::from_secs(2);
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
    /// The server's id on the ROME VI portal (a lowercase UUID), once it holds its license
    /// lease; absent before, and from servers older than this field. The launcher shows a server
    /// on the same PC with that id's portal page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}
/// A portal server id as the portal writes it: a UUID, lowercase.
pub fn portal_id(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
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
            && self.id.as_deref().is_none_or(portal_id)
    }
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
/// A bounded one-shot query: one stream on a new QUIC connection to `address`, trusted as
/// `trust` says, carrying `line` and its one-line answer, within [`TIMEOUT`] in all.
pub fn exchange(address: SocketAddr, trust: Trust, line: &str) -> Result<String, Error> {
    if line.len() > crate::FRAME_LIMIT || !line.is_ascii() || line.contains(['\n', '\r']) {
        return Err(Error::BadFrame);
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut config = romevi_quic::Config::game();
    config.connect_timeout = TIMEOUT;
    let endpoint = romevi_quic::Endpoint::client_for(address, config)?;
    let connection = endpoint.connect(address, trust)?;
    let stream = connection.open_bi(Some(deadline))?;
    stream.write_all(format!("{line}\n").as_bytes(), Some(deadline))?;
    let mut result = Vec::new();
    let mut buffer = [0; 512];
    loop {
        let count = stream.read(&mut buffer, Some(deadline))?;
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
            id: None,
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
    #[test]
    fn the_portal_id_is_sent_only_once_known() {
        let mut info = Info {
            name: "Community".into(),
            protocol: crate::VERSION.into(),
            mode: "free-roam".into(),
            players: 0,
            capacity: 8,
            password: false,
            sign_in: true,
            launcher: true,
            public_key: Some("a".repeat(64)),
            id: None,
        };
        // No lease yet: no `id` key at all, as older servers answer.
        let json = serde_json::to_value(&info).unwrap();
        assert!(json.get("id").is_none(), "{json}");
        let older: Info = decode(&encode(&json).unwrap()).unwrap();
        assert_eq!(older.id, None);
        info.id = Some("0193b3f2-7c1a-7d2e-9f00-1234567890ab".into());
        assert!(info.valid());
        let decoded: Info = decode(&encode(&info).unwrap()).unwrap();
        assert_eq!(decoded, info);
        assert_eq!(
            serde_json::to_value(&info).unwrap()["id"],
            "0193b3f2-7c1a-7d2e-9f00-1234567890ab"
        );
        for bad in [
            "",
            "0193B3F2-7C1A-7D2E-9F00-1234567890AB",
            "0193b3f27c1a7d2e9f001234567890ab",
            "0193b3f2-7c1a-7d2e-9f00-1234567890a\n",
        ] {
            info.id = Some(bad.into());
            assert!(!info.valid(), "{bad}");
        }
    }
}

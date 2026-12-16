// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What anyone may learn about a server, for the server list and the launcher: `PUBLIC 1` on a
//! stream of a new connection, answered `SERVER 1 <base64 of JSON>` ([`Info`]).
//!
//! It is public metadata only: never a key, a ticket or the roster. The server's own key is not
//! in it either, because a key a server states about itself proves nothing; the portal is what
//! vouches for servers' keys.
use crate::{
    Error, FRAME_LIMIT, MODE, PLAYER_CEILING,
    error::{closed, transport},
};
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use romevi_quic::Trust;
use serde::{Deserialize, Serialize};
use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};

/// The longest one [`exchange`] may take, connecting included.
pub const TIMEOUT: Duration = Duration::from_secs(2);

/// What a server says about itself. A key this side does not know is refused.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Info {
    pub name: String,
    /// The protocol version, in digits.
    pub protocol: String,
    /// `free-roam`.
    pub mode: String,
    /// The players on it now.
    pub players: usize,
    /// Its seats.
    pub capacity: usize,
    /// A guest key is needed.
    pub password: bool,
    /// Players sign in (profiles).
    pub sign_in: bool,
    /// The launcher must stay open while playing.
    pub launcher: bool,
    /// The key players sign in to, as 64 hex digits; written as `null` when there is none.
    pub public_key: Option<String>,
    /// The server's portal id: left out until the server knows it, and by older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// The length of a UUID's text.
const UUID_TEXT_LEN: usize = 36;
/// Where a UUID's text has its dashes.
const UUID_DASHES: [usize; 4] = [8, 13, 18, 23];
/// The most characters a server's name may have.
const MAX_NAME_CHARS: usize = 64;
/// The most digits a protocol version may have.
const MAX_PROTOCOL_DIGITS: usize = 8;
/// The length of a sign-in public key's text: 32 bytes as hex.
const PUBLIC_KEY_TEXT_LEN: usize = 64;
/// Room left in a frame for the words before an encoded value (`SERVER 1 `).
const FRAME_HEAD_ROOM: usize = 32;
/// The bytes one read of an answer takes.
const READ_BUFFER: usize = 2048;

/// A portal server id as the portal writes it: a UUID, lowercase.
pub fn portal_id(text: &str) -> bool {
    text.len() == UUID_TEXT_LEN
        && text.bytes().enumerate().all(|(i, b)| {
            if UUID_DASHES.contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

impl Info {
    /// Whether everything in it is within bounds and agrees with itself.
    pub fn valid(&self) -> bool {
        let name = !self.name.is_empty()
            && self.name.chars().count() <= MAX_NAME_CHARS
            && !self.name.chars().any(char::is_control);
        let protocol = (1..=MAX_PROTOCOL_DIGITS).contains(&self.protocol.len())
            && self.protocol.bytes().all(|b| b.is_ascii_digit());
        let seats = (2..=PLAYER_CEILING).contains(&self.capacity) && self.players <= self.capacity;
        let key = !self.sign_in
            || self.public_key.as_deref().is_some_and(|key| {
                key.len() == PUBLIC_KEY_TEXT_LEN && key.bytes().all(|b| b.is_ascii_hexdigit())
            });
        let id = self.id.as_deref().is_none_or(portal_id);
        name && protocol && self.mode == MODE && seats && key && id
    }
}

/// `value` as one word: its compact JSON in unpadded standard base64, short enough that
/// `SERVER 1 ` and the word fit one frame.
pub fn encode<T: Serialize>(value: &T) -> Result<String, Error> {
    let json = serde_json::to_vec(value).map_err(|_| Error::BadFrame)?;
    let text = STANDARD_NO_PAD.encode(json);
    if text.len() > FRAME_LIMIT - FRAME_HEAD_ROOM {
        return Err(Error::BadFrame);
    }
    Ok(text)
}

/// The value [`encode`] wrote. Padded base64 is refused.
pub fn decode<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, Error> {
    if value.len() > FRAME_LIMIT {
        return Err(Error::BadFrame);
    }
    let json = STANDARD_NO_PAD.decode(value).map_err(|_| Error::BadFrame)?;
    serde_json::from_slice(&json).map_err(|_| Error::BadFrame)
}

/// Ask a server one question on a new connection and read its one-line answer, all within
/// [`TIMEOUT`]. The answer comes without its newline.
pub fn exchange(address: SocketAddr, trust: Trust, line: &str) -> Result<String, Error> {
    if line.len() > FRAME_LIMIT || !line.is_ascii() || line.contains(['\n', '\r']) {
        return Err(Error::BadFrame);
    }
    let deadline = Instant::now() + TIMEOUT;
    let mut config = romevi_quic::Config::game();
    config.connect_timeout = TIMEOUT;
    let endpoint = romevi_quic::Endpoint::client_for(address, config).map_err(transport)?;
    let quic = endpoint.connect(address, trust).map_err(closed)?;
    let stream = quic.open_bi(Some(deadline)).map_err(transport)?;
    stream
        .write_all(format!("{line}\n").as_bytes(), Some(deadline))
        .map_err(transport)?;
    let mut answer = Vec::new();
    let mut buffer = [0u8; READ_BUFFER];
    loop {
        let read = stream
            .read(&mut buffer, Some(deadline))
            .map_err(transport)?;
        if read == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        let chunk = &buffer[..read];
        let end = chunk.iter().position(|&byte| byte == b'\n');
        answer.extend_from_slice(&chunk[..end.unwrap_or(read)]);
        if answer.len() > FRAME_LIMIT || !answer.is_ascii() {
            return Err(Error::BadFrame);
        }
        if end.is_some() {
            break;
        }
    }
    String::from_utf8(answer).map_err(|_| Error::BadFrame)
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn listed() -> Info {
        Info {
            name: "Café № 5".into(),
            protocol: "18".into(),
            mode: "free-roam".into(),
            players: 3,
            capacity: 8,
            password: true,
            sign_in: true,
            launcher: false,
            public_key: Some("Ab".repeat(32)),
            id: None,
        }
    }

    #[test]
    fn metadata_is_bounded_and_contains_no_session_secrets() {
        let info = listed();
        assert!(info.valid());
        let text = encode(&info).unwrap();
        assert!(text.is_ascii() && !text.contains('='));
        assert_eq!(decode::<Info>(&text).unwrap(), info);
        // `public_key` goes as `null` when there is none, and may be left out when read.
        let open = Info {
            sign_in: false,
            public_key: None,
            ..listed()
        };
        assert!(open.valid());
        assert!(serde_json::to_value(&open).unwrap()["public_key"].is_null());
        let mut json = serde_json::to_value(&open).unwrap();
        json.as_object_mut().unwrap().remove("public_key");
        assert_eq!(decode::<Info>(&encode(&json).unwrap()).unwrap(), open);

        for bad in [
            Info {
                players: 9,
                ..listed()
            },
            Info {
                name: "two\nlines".into(),
                ..listed()
            },
            Info {
                name: "n".repeat(65),
                ..listed()
            },
            Info {
                name: String::new(),
                ..listed()
            },
            Info {
                protocol: "18a".into(),
                ..listed()
            },
            Info {
                protocol: "123456789".into(),
                ..listed()
            },
            Info {
                mode: "story".into(),
                ..listed()
            },
            Info {
                capacity: 1,
                players: 0,
                ..listed()
            },
            Info {
                capacity: 129,
                ..listed()
            },
            Info {
                public_key: None,
                ..listed()
            },
            Info {
                public_key: Some("a".repeat(63)),
                ..listed()
            },
            Info {
                public_key: Some("g".repeat(64)),
                ..listed()
            },
        ] {
            assert!(!bad.valid(), "{bad:?}");
        }
        assert!(
            Info {
                name: "n".repeat(64),
                capacity: 128,
                ..listed()
            }
            .valid()
        );

        let mut extra = serde_json::to_value(&info).unwrap();
        extra["ticket"] = "t1.1.2.3".into();
        assert!(decode::<Info>(&encode(&extra).unwrap()).is_err());
        let padded = base64::engine::general_purpose::STANDARD.encode(b"{\"a\":1}");
        assert!(padded.ends_with('='));
        assert!(decode::<serde_json::Value>(&padded).is_err());
        assert!(encode(&"x".repeat(FRAME_LIMIT)).is_err());

        // A line that is not one line is refused before anything is connected.
        let nowhere: SocketAddr = "127.0.0.1:9".parse().unwrap();
        for line in ["PUBLIC 1\r", "PUBLIC\n1", "PUBLIC ü"] {
            assert!(
                matches!(
                    exchange(nowhere, Trust::Loopback, line),
                    Err(Error::BadFrame)
                ),
                "{line:?}"
            );
        }
    }
}

//! Packets: what the server and a player's game tell each other beyond events (protocol 11).
//!
//! Events are small and ride in `STATE`. A packet is one JSON document of up to
//! [`MAX_PACKET`] bytes on one line, sent as raw bytes after its frame: the game takes the
//! server's with `PULL` when `STATE` says some wait (`+<count>`), and sends its own with
//! `PUSH`. One `PULL` or `PUSH` carries several, a line each, up to [`MAX_PACKET`] bytes. They carry
//! what a page (NUI) is told and what it calls back with, and the natives the server runs in a
//! player's game with their results.
use crate::Error;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest packet, encoded.
pub const MAX_PACKET: usize = 256 * 1024;
/// The most packets kept for a player who has not taken them yet.
pub const MAX_PENDING: usize = 1024;
/// The most bytes kept for a player who has not taken them yet.
pub const MAX_PENDING_BYTES: usize = 4 * 1024 * 1024;
/// The most callbacks a game may send in a second. (A native's result is not counted: the
/// server only takes the ones it asked for.)
pub const MAX_PER_SECOND: usize = 60;

/// The packets in the bytes of one `PULL` or `PUSH`: one a line.
pub fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
}

/// From the server to a player's game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToClient {
    /// `SendNUIMessage`: hand `data` to the resource's page as a `message` event.
    #[serde(rename = "nui.message")]
    NuiMessage { resource: String, data: Value },
    /// `SetNuiFocus`: whether the resource's page has the keyboard (and the game does not),
    /// and whether it has the mouse, with a cursor.
    #[serde(rename = "nui.focus")]
    NuiFocus {
        resource: String,
        focus: bool,
        cursor: bool,
    },
    /// The answer to a page's callback (`fetch('https://<resource>/<name>')`).
    #[serde(rename = "nui.reply")]
    NuiReply { id: u64, status: u16, body: Value },
    /// Run a game native in this player's game. `id` 0: no result is wanted.
    #[serde(rename = "native")]
    Native {
        id: u64,
        name: String,
        args: Vec<Value>,
    },
}

/// From a player's game to the server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum ToServer {
    /// A page called `fetch('https://<resource>/<name>', { body })`.
    #[serde(rename = "nui.callback")]
    NuiCallback {
        resource: String,
        name: String,
        id: u64,
        body: Value,
    },
    /// What a native the server ran gave back, or why it could not run.
    #[serde(rename = "native.result")]
    NativeResult {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(default)]
        results: Vec<Value>,
    },
}

fn encode<T: Serialize>(packet: &T) -> Result<Vec<u8>, Error> {
    let bytes = serde_json::to_vec(packet).map_err(|_| Error::BadFrame)?;
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err(Error::BadFrame);
    }
    Ok(bytes)
}

fn decode<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T, Error> {
    if bytes.is_empty() || bytes.len() > MAX_PACKET {
        return Err(Error::BadFrame);
    }
    serde_json::from_slice(bytes).map_err(|_| Error::BadFrame)
}

impl ToClient {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode(self)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode(bytes)
    }
}

impl ToServer {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        encode(self)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn packets_round_trip_in_both_directions() {
        for packet in [
            ToClient::NuiMessage {
                resource: "hud".into(),
                data: json!({"action": "open", "items": [1, 2, 3]}),
            },
            ToClient::NuiFocus {
                resource: "hud".into(),
                focus: true,
                cursor: false,
            },
            ToClient::NuiReply {
                id: 7,
                status: 200,
                body: json!("ok"),
            },
            ToClient::Native {
                id: 3,
                name: "SET_PED_ARMOUR".into(),
                args: vec![json!(1), json!(100)],
            },
        ] {
            assert_eq!(ToClient::decode(&packet.encode().unwrap()).unwrap(), packet);
        }
        for packet in [
            ToServer::NuiCallback {
                resource: "hud".into(),
                name: "close".into(),
                id: 7,
                body: json!({"x": 1}),
            },
            ToServer::NativeResult {
                id: 3,
                error: None,
                results: vec![json!(100)],
            },
            ToServer::NativeResult {
                id: 4,
                error: Some("unknown native".into()),
                results: vec![],
            },
        ] {
            assert_eq!(ToServer::decode(&packet.encode().unwrap()).unwrap(), packet);
        }
        assert_eq!(
            String::from_utf8(
                ToClient::NuiFocus {
                    resource: "hud".into(),
                    focus: true,
                    cursor: true
                }
                .encode()
                .unwrap()
            )
            .unwrap(),
            r#"{"t":"nui.focus","resource":"hud","focus":true,"cursor":true}"#
        );
    }

    #[test]
    fn oversized_and_unknown_packets_are_refused() {
        let big = ToClient::NuiMessage {
            resource: "hud".into(),
            data: json!("x".repeat(MAX_PACKET)),
        };
        assert!(big.encode().is_err());
        assert!(ToClient::decode(br#"{"t":"format.disk"}"#).is_err());
        assert!(ToServer::decode(b"").is_err());
        assert!(ToServer::decode(&vec![b' '; MAX_PACKET + 1]).is_err());
    }
}

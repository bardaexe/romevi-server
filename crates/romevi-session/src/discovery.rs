// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::{Error, MODE, PLAYER_CEILING};
use romevi_quic::Trust;
use serde::{Deserialize, Serialize}; // B-a stub
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
pub const TIMEOUT: Duration = Duration::from_secs(2); // B-a §11.1 TIMEOUT
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)] #[serde(deny_unknown_fields)] pub struct Info { pub name: String, pub protocol: String, pub mode: String, pub players: usize, pub capacity: usize, pub password: bool, pub sign_in: bool, pub launcher: bool, pub public_key: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] pub id: Option<String>, } // B-a §11.2 Info
/// A portal server id as the portal writes it: a UUID, lowercase.
pub fn portal_id(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}
impl Info { pub fn valid(&self) -> bool { todo!("B-a §11.3 valid") } }
pub fn encode<T: Serialize>(value: &T) -> Result<String, Error> { let _ = value; todo!("B-a §11.4 encode") }
pub fn decode<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, Error> { let _ = value; todo!("B-a §11.5 decode") }
pub fn exchange(address: SocketAddr, trust: Trust, line: &str) -> Result<String, Error> { let _ = (address, trust, line); todo!("B-a §11.6 exchange") }
#[cfg(test)]
mod tests {
    use super::*; // B-a stub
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
} // B-a stub

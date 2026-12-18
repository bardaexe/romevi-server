// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's part in reaching a server behind a router: the punches it asks of the server
//! for players joining it from the server list who cannot get in directly
//! (`romevi_link::punch`). A player's address reaches this server only when that player asks to
//! join it.
use std::{net::SocketAddr, time::Duration};

use serde_json::Value;

use super::client::{Portal, PortalError};

/// How long the portal holds a request for punches open when none is waiting: under the
/// client's call timeout.
pub const PUNCH_WAIT: Duration = Duration::from_secs(15);
/// The most punches taken from one answer.
const MAX_PUNCHES: usize = 32;

impl Portal {
    /// The addresses players joining through the router want knocked on: the portal answers as
    /// soon as one asks, or after [`PUNCH_WAIT`] with none.
    pub fn punches(&self) -> Result<Vec<SocketAddr>, PortalError> {
        let path = format!("/api/v1/game/punches?wait={}", PUNCH_WAIT.as_secs());
        Ok(punches(&self.get_json(&path)?))
    }
}

/// The addresses in the portal's answer: each one a player's socket outside, which a knock may
/// go to (no port 0, no unspecified, multicast or broadcast address).
pub(crate) fn punches(reply: &Value) -> Vec<SocketAddr> {
    reply
        .get("punches")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_PUNCHES)
        .filter_map(|punch| punch.get("address")?.as_str()?.parse::<SocketAddr>().ok())
        .filter(|address| {
            let ip = address.ip().to_canonical();
            let broadcast = matches!(ip, std::net::IpAddr::V4(v4) if v4.is_broadcast());
            address.port() != 0 && !ip.is_unspecified() && !ip.is_multicast() && !broadcast
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_addresses_a_knock_may_go_to_are_taken() {
        let reply = json!({ "punches": [
            { "id": "1", "address": "203.0.113.9:51000" },
            { "id": "2", "address": "[2001:db8::5]:6000" },
            { "id": "3", "address": "0.0.0.0:5000" },
            { "id": "4", "address": "224.0.0.1:5000" },
            { "id": "5", "address": "255.255.255.255:5000" },
            { "id": "6", "address": "203.0.113.9:0" },
            { "id": "7", "address": "nonsense" },
            { "id": "8" },
        ] });
        assert_eq!(
            punches(&reply),
            [
                "203.0.113.9:51000".parse::<SocketAddr>().unwrap(),
                "[2001:db8::5]:6000".parse().unwrap()
            ]
        );
        assert!(punches(&json!({})).is_empty());
    }
}

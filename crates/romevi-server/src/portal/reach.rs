// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The portal's part in reaching a server behind a router: invite codes, which the owner makes
//! on the console and hands to friends, and the punches the portal asks of the server for the
//! players who use one (`romevi_link::punch`).
//!
//! The portal makes the codes (long and random, so they cannot be guessed), keeps only their
//! hash, lets them expire, and limits how often anyone may try one. A player's address reaches
//! this server only when that player asks to join it.
use std::{net::SocketAddr, time::Duration};

use serde_json::{Value, json};

use super::client::{Portal, PortalError, unexpected};

/// The longest an invite code lasts, in hours: a week.
pub const MAX_INVITE_HOURS: u32 = 7 * 24;
/// How long the portal holds a request for punches open when none is waiting: under the
/// client's call timeout.
pub const PUNCH_WAIT: Duration = Duration::from_secs(15);
/// The most punches taken from one answer.
const MAX_PUNCHES: usize = 32;
/// The longest code or time taken from the portal, in bytes.
const MAX_FIELD: usize = 64;

/// An invite code, as the portal made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    /// What players type in the launcher (`ABCD-EFGH-JKMN`).
    pub code: String,
    /// When it stops working (RFC 3339, UTC).
    pub expires_at: String,
}

impl Portal {
    /// A new invite code for this server, lasting `hours` (1 to [`MAX_INVITE_HOURS`]).
    pub fn create_invite(&self, hours: u32) -> Result<Invite, PortalError> {
        let body =
            json!({ "instance_id": self.instance(), "hours": hours.clamp(1, MAX_INVITE_HOURS) });
        invite(&self.post("/api/v1/game/invites", &body)?)
    }

    /// Ends every invite code of this server at once: how many were still live.
    pub fn revoke_invites(&self) -> Result<u64, PortalError> {
        let body = json!({ "instance_id": self.instance() });
        let reply = self.post("/api/v1/game/invites/revoke", &body)?;
        reply
            .get("revoked")
            .and_then(Value::as_u64)
            .ok_or_else(|| unexpected("revoked"))
    }

    /// The addresses players who are joining by invite want knocked on: the portal answers as
    /// soon as one asks, or after [`PUNCH_WAIT`] with none.
    pub fn punches(&self) -> Result<Vec<SocketAddr>, PortalError> {
        let path = format!("/api/v1/game/punches?wait={}", PUNCH_WAIT.as_secs());
        Ok(punches(&self.get_json(&path)?))
    }
}

/// The invite in the portal's answer.
fn invite(reply: &Value) -> Result<Invite, PortalError> {
    let field = |key: &str| {
        reply
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| {
                !text.is_empty()
                    && text.len() <= MAX_FIELD
                    && text.bytes().all(|byte| byte.is_ascii_graphic())
            })
            .map(str::to_owned)
            .ok_or_else(|| unexpected(key))
    };
    Ok(Invite {
        code: field("code")?,
        expires_at: field("expires_at")?,
    })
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

    #[test]
    fn an_invite_needs_its_code_and_its_end() {
        let made =
            invite(&json!({ "code": "ABCD-EFGH-JKMN", "expires_at": "2026-12-18T10:00:00Z" }))
                .unwrap();
        assert_eq!(made.code, "ABCD-EFGH-JKMN");
        assert!(invite(&json!({ "code": "ABCD" })).is_err());
        assert!(invite(&json!({ "code": "a b", "expires_at": "x" })).is_err());
    }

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

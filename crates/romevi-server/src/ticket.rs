// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sign-in tickets: what the launcher gets from the server after the portal's
//! join ticket proved who the player is ([`crate::auth`]), and what the game
//! later shows to join.
//!
//! `t1.<profile id hex>.<expiry, unix seconds hex>.<HMAC-SHA256 hex>`. Only
//! the server knows the key, so only the server can make one; checking one
//! needs no call to the portal. A ticket holds no portal token.

use hmac::{Hmac, Mac};
use sha2::Sha256;

type Signer = Hmac<Sha256>;

/// The server's ticket key: 32 random bytes, kept in its database.
#[derive(Clone)]
pub struct Key([u8; 32]);

impl Key {
    pub fn random() -> anyhow::Result<Self> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no random source: {e}"))?;
        Ok(Self(bytes))
    }

    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    fn signer(&self, body: &str) -> Signer {
        let mut signer = Signer::new_from_slice(&self.0).expect("HMAC takes any key length");
        signer.update(body.as_bytes());
        signer
    }

    /// A ticket for `profile` that holds until `expires` (unix seconds).
    pub fn issue(&self, profile: u64, expires: u64) -> String {
        let body = format!("t1.{profile:x}.{expires:x}");
        let mac = self.signer(&body).finalize().into_bytes();
        let mut out = body;
        out.push('.');
        for byte in mac {
            out.push_str(&format!("{byte:02x}"));
        }
        out
    }

    /// The profile a ticket names, if this server made it and it holds at
    /// `now`. The signature is compared in constant time.
    pub fn check(&self, ticket: &str, now: u64) -> Result<u64, TicketError> {
        if ticket.len() > 128 {
            return Err(TicketError::Malformed);
        }
        let (body, mac) = ticket.rsplit_once('.').ok_or(TicketError::Malformed)?;
        let mut fields = body.split('.');
        let (Some("t1"), Some(profile), Some(expires), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(TicketError::Malformed);
        };
        let profile = u64::from_str_radix(profile, 16).map_err(|_| TicketError::Malformed)?;
        let expires = u64::from_str_radix(expires, 16).map_err(|_| TicketError::Malformed)?;
        let mac = hex(mac).ok_or(TicketError::Malformed)?;
        self.signer(body)
            .verify_slice(&mac)
            .map_err(|_| TicketError::Forged)?;
        if now >= expires {
            return Err(TicketError::Expired);
        }
        Ok(profile)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketError {
    Malformed,
    Forged,
    Expired,
}

fn hex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 64 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_names_its_profile_until_it_expires() {
        let key = Key::from_bytes([7; 32]);
        let ticket = key.issue(1_578_705_993_343_176_724, 1_000);
        assert_eq!(key.check(&ticket, 999), Ok(1_578_705_993_343_176_724));
        assert_eq!(key.check(&ticket, 1_000), Err(TicketError::Expired));
    }

    #[test]
    fn a_changed_or_foreign_ticket_is_refused() {
        let key = Key::from_bytes([7; 32]);
        let ticket = key.issue(42, 1_000);
        let other = Key::from_bytes([8; 32]);
        assert_eq!(other.check(&ticket, 0), Err(TicketError::Forged));
        let raised = ticket.replacen(".3e8.", ".fffffff.", 1);
        assert_eq!(key.check(&raised, 0), Err(TicketError::Forged));
        let someone_else = ticket.replacen("t1.2a.", "t1.2b.", 1);
        assert_eq!(key.check(&someone_else, 0), Err(TicketError::Forged));
        assert_eq!(key.check("t1.2a.3e8.zz", 0), Err(TicketError::Malformed));
        assert_eq!(key.check("hello", 0), Err(TicketError::Malformed));
    }

    #[test]
    fn random_keys_differ() {
        assert_ne!(
            Key::random().unwrap().bytes(),
            Key::random().unwrap().bytes()
        );
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server tickets: what the launcher gets from `AUTH` and the game shows in `JOIN`.
//!
//! `t1.<profile hex>.<expiry hex>.<mac hex>`, the mac an HMAC-SHA256 under this server's own key
//! over everything before the last dot. Only this server can make one, and checking one needs
//! nothing but the key. A ticket carries no portal token.

use hmac::{Hmac, Mac};
use sha2::Sha256;

type Signer = Hmac<Sha256>;

/// The longest ticket looked at.
const MAX_TICKET: usize = 128;
/// The ticket form this module makes and reads.
const FORM: &str = "t1";

/// The server's ticket key: 32 bytes.
#[derive(Clone)]
pub struct Key([u8; 32]);

impl Key {
    /// A new key from the operating system's random source.
    pub fn random() -> anyhow::Result<Self> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes)
            .map_err(|error| anyhow::anyhow!("no random bytes for a key: {error}"))?;
        Ok(Self(bytes))
    }

    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    fn signer(&self) -> Signer {
        Signer::new_from_slice(&self.0).expect("HMAC takes a key of any length")
    }

    /// A ticket for `profile` that holds until `expires` (Unix seconds).
    pub fn issue(&self, profile: u64, expires: u64) -> String {
        let body = format!("{FORM}.{profile:x}.{expires:x}");
        let mac = self.signer().chain_update(body.as_bytes()).finalize();
        format!("{body}.{}", hex(&mac.into_bytes()))
    }

    /// The profile `ticket` names, if this key made it and it still holds at `now`.
    pub fn check(&self, ticket: &str, now: u64) -> Result<u64, TicketError> {
        if ticket.len() > MAX_TICKET {
            return Err(TicketError::Malformed);
        }
        let (body, mac) = ticket.rsplit_once('.').ok_or(TicketError::Malformed)?;
        let mut fields = body.split('.');
        let (Some(FORM), Some(profile), Some(expiry), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(TicketError::Malformed);
        };
        let profile = number(profile).ok_or(TicketError::Malformed)?;
        let expiry = number(expiry).ok_or(TicketError::Malformed)?;
        let mac = unhex32(mac).ok_or(TicketError::Malformed)?;
        self.signer()
            .chain_update(body.as_bytes())
            .verify_slice(&mac)
            .map_err(|_| TicketError::Forged)?;
        if now >= expiry {
            return Err(TicketError::Expired);
        }
        Ok(profile)
    }
}

/// Why a ticket was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketError {
    Malformed,
    Forged,
    Expired,
}

/// A `u64` in hex digits only (no sign, no prefix), either case.
fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(text, 16).ok()
}

fn unhex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    let mut bytes = [0; 32];
    for (byte, &[high, low]) in bytes.iter_mut().zip(pairs) {
        *byte = (digit(high)? << 4) | digit(low)?;
    }
    Some(bytes)
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|value| value as u8)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_names_its_profile_until_it_expires() {
        let key = Key::from_bytes([7; 32]);
        let profile = 1_578_705_993_343_176_724;
        let ticket = key.issue(profile, 1000);
        assert_eq!(key.check(&ticket, 999), Ok(profile));
        assert_eq!(key.check(&ticket, 1000), Err(TicketError::Expired));
    }

    #[test]
    fn a_changed_or_foreign_ticket_is_refused() {
        let key = Key::from_bytes([7; 32]);
        let ticket = key.issue(42, 1000);
        assert_eq!(
            Key::from_bytes([8; 32]).check(&ticket, 0),
            Err(TicketError::Forged)
        );
        let later = ticket.replace(".3e8.", ".fffffff.");
        assert_eq!(key.check(&later, 0), Err(TicketError::Forged));
        let other = ticket.replace("t1.2a.", "t1.2b.");
        assert_eq!(key.check(&other, 0), Err(TicketError::Forged));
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

    #[test]
    fn the_text_form_is_fixed_and_long_input_is_refused() {
        let key = Key::from_bytes([7; 32]);
        let ticket = key.issue(42, 1000);
        let mac = ticket.strip_prefix("t1.2a.3e8.").expect("the form");
        assert_eq!(mac.len(), 64);
        assert!(mac.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        // Upper-case hex reads too: the mac is checked over the text as it came.
        assert_eq!(
            key.check(&ticket.replace(mac, &mac.to_uppercase()), 0),
            Ok(42)
        );
        // Leading zeros make a ticket this key did sign as long as wanted: 128 bytes is read,
        // 129 is not.
        let padded = |zeros: usize| {
            let body = format!("t1.{}2a.3e8", "0".repeat(zeros));
            let mac = key.signer().chain_update(body.as_bytes()).finalize();
            format!("{body}.{}", hex(&mac.into_bytes()))
        };
        assert_eq!(padded(54).len(), 128);
        assert_eq!(key.check(&padded(54), 0), Ok(42));
        assert_eq!(padded(55).len(), 129);
        assert_eq!(key.check(&padded(55), 0), Err(TicketError::Malformed));
    }
}

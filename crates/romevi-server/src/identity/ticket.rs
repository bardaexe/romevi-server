// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server tickets: what the launcher gets from `AUTH` and the game shows in `JOIN`.
//!
//! `t1.<profile hex>.<expiry hex>.<mac hex>`, the mac an HMAC-SHA256 under this server's own key
//! over everything before the last dot. Only this server can make one, and checking one needs
//! nothing but the key. A ticket carries no portal token.

use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::store::accounts::{SECRET_LEN, Store, random_secret};

type Signer = Hmac<Sha256>;

/// The longest ticket looked at.
const MAX_TICKET: usize = 128;
/// The ticket form this module makes and reads.
const FORM: &str = "t1";
/// An HMAC-SHA256, in bytes; two hex digits each in a ticket.
const MAC_LEN: usize = 32;

/// The server's ticket key: 32 bytes.
#[derive(Clone)]
pub struct Key([u8; SECRET_LEN]);

impl Key {
    /// A new key from the operating system's random source.
    pub fn random() -> anyhow::Result<Self> {
        Ok(Self(random_secret()?))
    }

    /// The key `store` keeps.
    pub fn stored_in(store: &Store) -> anyhow::Result<Self> {
        Ok(Self(store.ticket_secret()?))
    }

    pub const fn from_bytes(bytes: [u8; SECRET_LEN]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(&self) -> &[u8; SECRET_LEN] {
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
        let parts = Parts::read(ticket).ok_or(TicketError::Malformed)?;
        let mut signer = self.signer();
        signer.update(parts.signed.as_bytes());
        match signer.verify_slice(&parts.mac) {
            Err(_) => Err(TicketError::Forged),
            Ok(()) if parts.expiry <= now => Err(TicketError::Expired),
            Ok(()) => Ok(parts.profile),
        }
    }
}

/// A ticket's parts, read but not yet trusted.
struct Parts<'t> {
    /// Everything before the last dot, exactly as it came: what the mac covers.
    signed: &'t str,
    profile: u64,
    expiry: u64,
    mac: [u8; MAC_LEN],
}

impl<'t> Parts<'t> {
    /// `t1.<profile>.<expiry>.<mac>`, at most [`MAX_TICKET`] bytes; anything else is none.
    fn read(ticket: &'t str) -> Option<Self> {
        if ticket.len() > MAX_TICKET {
            return None;
        }
        let last_dot = ticket.rfind('.')?;
        let signed = &ticket[..last_dot];
        let numbers = signed.strip_prefix(FORM)?.strip_prefix('.')?;
        let (profile, expiry) = numbers.split_once('.')?;
        Some(Self {
            signed,
            profile: number(profile)?,
            expiry: number(expiry)?,
            mac: unhex32(&ticket[last_dot + 1..])?,
        })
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

fn unhex32(text: &str) -> Option<[u8; MAC_LEN]> {
    if text.len() != MAC_LEN * 2 {
        return None;
    }
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    let mut bytes = [0; MAC_LEN];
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

    /// The key the tests sign with: 32 bytes of `fill`.
    fn filled(fill: u8) -> Key {
        Key::from_bytes([fill; 32])
    }

    #[test]
    fn a_ticket_names_its_profile_until_it_expires() {
        const PROFILE: u64 = 1_578_705_993_343_176_724;
        const EXPIRY: u64 = 1000;
        let ticket = filled(7).issue(PROFILE, EXPIRY);
        let at = |now| filled(7).check(&ticket, now);
        assert_eq!(at(0), Ok(PROFILE));
        assert_eq!(at(EXPIRY - 1), Ok(PROFILE));
        assert_eq!(at(EXPIRY), Err(TicketError::Expired));
        assert_eq!(at(u64::MAX), Err(TicketError::Expired));
    }

    #[test]
    fn a_changed_or_foreign_ticket_is_refused() {
        let ours = filled(7);
        let ticket = ours.issue(42, 1000);
        // Signed with another key, or changed after signing: forged.
        assert_eq!(filled(8).check(&ticket, 0), Err(TicketError::Forged));
        for (from, to) in [(".3e8.", ".fffffff."), ("t1.2a.", "t1.2b.")] {
            let changed = ticket.replace(from, to);
            assert_ne!(changed, ticket);
            assert_eq!(
                ours.check(&changed, 0),
                Err(TicketError::Forged),
                "{changed}"
            );
        }
        // Not a ticket at all.
        for text in ["t1.2a.3e8.zz", "hello", "", "t2.2a.3e8.00", "t1.2a.3e8"] {
            assert_eq!(ours.check(text, 0), Err(TicketError::Malformed), "{text}");
        }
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

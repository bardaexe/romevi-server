// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The checks on names, keys, tickets, leases and tokens, and on a frame's fields.

use crate::Error;
use std::str::FromStr;

/// The longest player name.
const MAX_NAME: usize = 20;
/// The longest sign-in ticket.
const MAX_TICKET: usize = 128;
/// The shortest guest key.
const MIN_KEY: usize = 16;
/// The longest guest key.
const MAX_KEY: usize = 64;
/// The length of a lease's digits: 32 bytes as hex.
const LEASE_DIGITS: usize = 64;
/// The longest session token.
const MAX_TOKEN: usize = 64;

/// Whether `value` is `min` to `max` bytes, each an ASCII letter, a digit or one of `extra`.
fn word(value: &str, min: usize, max: usize, extra: &[u8]) -> bool {
    (min..=max).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || extra.contains(&byte))
}

/// A player name: 1 to 20 ASCII letters, digits, `-` or `_`.
pub fn validate_name(value: &str) -> Result<(), Error> {
    if word(value, 1, MAX_NAME, b"-_") {
        Ok(())
    } else {
        Err(Error::Name)
    }
}

/// A launcher sign-in ticket as the game passes it on: 1 to 128 ASCII letters, digits or `.`.
/// Only the server reads what is inside.
pub fn validate_ticket(value: &str) -> Result<(), Error> {
    if word(value, 1, MAX_TICKET, b".") {
        Ok(())
    } else {
        Err(Error::Ticket)
    }
}

/// A server's guest key: empty for an open server, otherwise 16 to 64 ASCII letters, digits,
/// `-` or `_`.
pub fn validate_key(value: &str) -> Result<(), Error> {
    if value.is_empty() || word(value, MIN_KEY, MAX_KEY, b"-_") {
        Ok(())
    } else {
        Err(Error::Key)
    }
}

/// A key as a request carries it: `-` stands for none.
pub(crate) fn key_word(key: &str) -> &str {
    if key.is_empty() { "-" } else { key }
}

/// A launcher lease: `l1.` and 64 hex digits.
pub(crate) fn check_lease(value: &str) -> Result<(), Error> {
    match value.strip_prefix("l1.") {
        Some(digits)
            if digits.len() == LEASE_DIGITS && digits.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Ok(())
        }
        _ => Err(Error::Launcher),
    }
}

/// A session token as the game keeps it: opaque, one word of 1 to 64 ASCII letters, digits,
/// `-` or `_`, sent back exactly as it came.
pub(crate) fn check_token(value: &str) -> Result<(), Error> {
    if word(value, 1, MAX_TOKEN, b"-_") {
        Ok(())
    } else {
        Err(Error::BadFrame)
    }
}

/// One field of a frame: missing or unreadable as `T`, the frame is malformed.
pub fn parse_field<T: FromStr>(field: Option<&str>) -> Result<T, Error> {
    field
        .and_then(|field| field.parse().ok())
        .ok_or(Error::BadFrame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keys_and_tickets_are_checked_at_their_bounds() {
        assert!(validate_name(&"a".repeat(20)).is_ok());
        assert!(validate_name("Ana_b-1").is_ok());
        for bad in [
            "a".repeat(21),
            String::new(),
            "two words".into(),
            "é".into(),
        ] {
            assert!(matches!(validate_name(&bad), Err(Error::Name)), "{bad}");
        }
        for good in [
            String::new(),
            "k".repeat(16),
            "k".repeat(64),
            "key-of_16-chars-".into(),
        ] {
            assert!(validate_key(&good).is_ok(), "{good}");
        }
        for bad in [
            "k".repeat(15),
            "k".repeat(65),
            format!("{}.", "k".repeat(16)),
        ] {
            assert!(matches!(validate_key(&bad), Err(Error::Key)), "{bad}");
        }
        assert!(validate_ticket(&"t".repeat(128)).is_ok());
        assert!(validate_ticket("t1.12.1700000000.abcDEF").is_ok());
        for bad in ["t".repeat(129), String::new(), "t1-12".into()] {
            assert!(matches!(validate_ticket(&bad), Err(Error::Ticket)), "{bad}");
        }
    }
}

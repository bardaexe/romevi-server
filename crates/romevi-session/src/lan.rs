// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Finding servers on this PC and the home network, without the portal: most routers do not
//! lead their own internet address back inside, so a player could not join the server started
//! in the same house by its listed address.
//!
//! A launcher sends `ROMEVI-LAN? 1 <nonce>` in one UDP datagram to each of [`PORTS`] on this PC
//! and the network's broadcast address. Each server listens on the first of those ports that is
//! free (so several can run on one PC) and answers a question from a home address only
//! ([`is_home`]) with `ROMEVI-LAN! 1 <nonce> <word>`: [`Found`] as one word
//! ([`crate::discovery::encode`]): its public facts, the game port to join at the address the
//! answer came from, and its server key.
//!
//! An answer proves nothing: anyone on the network could send one. Joining still pins the key
//! the answer names, and a server that names a portal id is checked against the key the portal
//! vouches for, as a listed server is.

use crate::discovery::{self, Info};
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use std::ops::RangeInclusive;

/// The UDP ports servers answer on: the first free one each.
pub const PORTS: RangeInclusive<u16> = 46070..=46077;
/// What a question starts with.
const QUESTION: &str = "ROMEVI-LAN? 1 ";
/// What an answer starts with.
const ANSWER: &str = "ROMEVI-LAN! 1 ";
/// The largest datagram either side sends or reads: fits every network unfragmented.
pub const LARGEST: usize = 1200;
/// A nonce's fewest and most hex digits.
const NONCE_DIGITS: RangeInclusive<usize> = 16..=32;
/// A server key's hex digits (32 bytes).
const KEY_DIGITS: usize = 64;
/// IPv6 unique local addresses: `fc00::/7`'s first byte, masked.
const UNIQUE_LOCAL: (u16, u16) = (0xfe00, 0xfc00);
/// IPv6 link-local addresses: `fe80::/10`'s first bits, masked.
const LINK_LOCAL_V6: (u16, u16) = (0xffc0, 0xfe80);

/// What a server says about itself on the home network.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Found {
    /// The UDP port to join at, at the address the answer came from.
    pub port: u16,
    /// The server key (64 hex digits) a join pins.
    pub key: String,
    /// Its public facts, as `PUBLIC 1` gives them.
    pub info: Info,
}

impl Found {
    /// Whether everything in it is within bounds.
    pub fn valid(&self) -> bool {
        self.port != 0
            && self.key.len() == KEY_DIGITS
            && self.key.bytes().all(|byte| byte.is_ascii_hexdigit())
            && self.info.valid()
    }
}

/// Whether `ip` is this PC or on a home network: loopback, private, link-local (and IPv6's
/// unique local and link-local). Only those are answered.
pub fn is_home(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback()
                || first & UNIQUE_LOCAL.0 == UNIQUE_LOCAL.1
                || first & LINK_LOCAL_V6.0 == LINK_LOCAL_V6.1
        }
    }
}

fn valid_nonce(nonce: &str) -> bool {
    NONCE_DIGITS.contains(&nonce.len()) && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The question, with the asker's `nonce` (16 to 32 hex digits): `None` for another nonce.
pub fn question(nonce: &str) -> Option<Vec<u8>> {
    valid_nonce(nonce).then(|| format!("{QUESTION}{nonce}").into_bytes())
}

/// The nonce of a question, if `datagram` is one.
pub fn read_question(datagram: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(datagram).ok()?;
    let nonce = text.strip_prefix(QUESTION)?;
    valid_nonce(nonce).then_some(nonce)
}

/// The answer to the question with `nonce`; `None` if it would not fit one datagram.
pub fn answer(nonce: &str, found: &Found) -> Option<Vec<u8>> {
    if !valid_nonce(nonce) {
        return None;
    }
    let word = discovery::encode(found).ok()?;
    let answer = format!("{ANSWER}{nonce} {word}");
    (answer.len() <= LARGEST).then(|| answer.into_bytes())
}

/// What an answer to the question with `nonce` says, if `datagram` is one and it holds.
pub fn read_answer(datagram: &[u8], nonce: &str) -> Option<Found> {
    if datagram.len() > LARGEST {
        return None;
    }
    let text = std::str::from_utf8(datagram).ok()?;
    let (answered, word) = text.strip_prefix(ANSWER)?.split_once(' ')?;
    if answered != nonce {
        return None;
    }
    let found: Found = discovery::decode(word).ok()?;
    found.valid().then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONCE: &str = "0123456789abcdef";

    fn found() -> Found {
        Found {
            port: 46060,
            key: "ab".repeat(32),
            info: Info {
                name: "Home".into(),
                protocol: crate::VERSION.into(),
                mode: crate::MODE.into(),
                players: 1,
                capacity: 8,
                password: false,
                sign_in: true,
                launcher: true,
                public_key: Some("cd".repeat(32)),
                id: None,
            },
        }
    }

    #[test]
    fn a_question_is_answered_with_its_nonce_and_read_back() {
        let asked = question(NONCE).unwrap();
        assert_eq!(read_question(&asked), Some(NONCE));
        let answer = answer(NONCE, &found()).unwrap();
        assert!(answer.len() <= LARGEST);
        assert_eq!(read_answer(&answer, NONCE), Some(found()));
        // An answer to someone else's question, or a cut one, says nothing.
        assert_eq!(read_answer(&answer, "fedcba9876543210"), None);
        assert_eq!(read_answer(&answer[..answer.len() - 2], NONCE), None);
    }

    #[test]
    fn nonces_are_hex_of_a_sensible_length() {
        for nonce in ["", "0123", "0123456789abcdeg", &"a".repeat(33)] {
            assert!(question(nonce).is_none(), "{nonce}");
        }
        assert_eq!(read_question(b"ROMEVI-LAN? 1 0123"), None);
        assert_eq!(read_question(b"ROMEVI-LAN? 2 0123456789abcdef"), None);
    }

    #[test]
    fn an_answer_with_a_bad_key_or_port_is_not_taken() {
        let mut bad = found();
        bad.key = "zz".repeat(32);
        assert!(!bad.valid());
        let mut word = answer(NONCE, &found()).unwrap();
        word.truncate(ANSWER.len() + NONCE.len() + 1);
        word.extend_from_slice(discovery::encode(&bad).unwrap().as_bytes());
        assert_eq!(read_answer(&word, NONCE), None);
        bad = found();
        bad.port = 0;
        assert!(!bad.valid());
    }

    #[test]
    fn only_home_addresses_are_home() {
        for home in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.20",
            "172.16.0.9",
            "169.254.3.4",
            "::1",
            "fd00::5",
            "fe80::1",
            "::ffff:192.168.0.2",
        ] {
            assert!(is_home(home.parse().unwrap()), "{home}");
        }
        for away in ["8.8.8.8", "100.64.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!is_home(away.parse().unwrap()), "{away}");
        }
    }
}

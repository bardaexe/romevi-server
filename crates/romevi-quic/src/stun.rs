// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! STUN's Binding request and success answer (RFC 8489), the little of it that asks a STUN
//! server which address and port a router gives a socket outside, and the knock: a datagram that
//! opens a router's way back to someone about to connect.
//!
//! Neither looks like QUIC: their first byte has the long-header and the fixed bit clear, which
//! no packet of ours has ([`is_beside_quic`]), so an endpoint takes them aside instead of giving
//! them to QUIC.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// A QUIC packet's long-header bit (RFC 9000 section 17.2).
const LONG_HEADER: u8 = 0x80;
/// A QUIC packet's fixed bit (RFC 9000 section 17.2), set on every packet of ours: our
/// endpoints never offer to have it greased (RFC 9287).
const FIXED_BIT: u8 = 0x40;
/// STUN's magic cookie (RFC 8489 section 5).
const COOKIE: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
/// A Binding request's message type (RFC 8489 section 5).
const BINDING_REQUEST: [u8; 2] = [0x00, 0x01];
/// A Binding success answer's message type.
const BINDING_SUCCESS: [u8; 2] = [0x01, 0x01];
/// A STUN header: type, length, cookie, transaction id.
const HEADER: usize = 20;
/// Where the cookie starts in the header.
const COOKIE_AT: usize = 4;
/// Where the transaction id starts in the header.
const TRANSACTION_AT: usize = 8;
/// An attribute's header: type and length.
const ATTRIBUTE_HEADER: usize = 4;
/// Attributes are padded to whole words of this many bytes.
const WORD: usize = 4;
/// XOR-MAPPED-ADDRESS (RFC 8489 section 14.2): the address seen, masked with the cookie.
const XOR_MAPPED_ADDRESS: u16 = 0x0020;
/// MAPPED-ADDRESS (RFC 8489 section 14.1): the address seen, plain (older servers).
const MAPPED_ADDRESS: u16 = 0x0001;
/// The family byte of an IPv4 address in an address attribute.
const FAMILY_V4: u8 = 0x01;
/// The family byte of an IPv6 address.
const FAMILY_V6: u8 = 0x02;
/// An address attribute's bytes before the address: reserved, family, port.
const ADDRESS_HEAD: usize = 4;
/// The bytes of an IPv4 and of an IPv6 address.
const V4_BYTES: usize = 4;
const V6_BYTES: usize = 16;

/// The bytes of a STUN transaction id.
pub const TRANSACTION_BYTES: usize = 12;
/// A STUN transaction id: random, so only the server asked can answer.
pub type Transaction = [u8; TRANSACTION_BYTES];

/// What a knock says. Its first byte keeps it beside QUIC; a STUN message's second byte is never
/// `R`, so it is not one either. A knock that arrives is dropped: it only had to pass the
/// router.
pub const KNOCK: &[u8] = b"\x05ROMEVI-KNOCK-1";

/// Whether a datagram is not QUIC (a STUN answer, a knock): its first byte has neither the
/// long-header nor the fixed bit.
pub fn is_beside_quic(datagram: &[u8]) -> bool {
    datagram
        .first()
        .is_some_and(|first| first & (LONG_HEADER | FIXED_BIT) == 0)
}

/// Whether a datagram is a knock.
pub fn is_knock(datagram: &[u8]) -> bool {
    datagram == KNOCK
}

/// A Binding request with no attributes.
pub fn request(transaction: &Transaction) -> [u8; HEADER] {
    let mut message = [0u8; HEADER];
    message[..2].copy_from_slice(&BINDING_REQUEST);
    // Bytes 2 and 3: the attributes' length, none.
    message[COOKIE_AT..TRANSACTION_AT].copy_from_slice(&COOKIE);
    message[TRANSACTION_AT..].copy_from_slice(transaction);
    message
}

/// The address a Binding success answer to `transaction` names (XOR-MAPPED-ADDRESS, else
/// MAPPED-ADDRESS); `None` for anything else.
pub fn outside_address(answer: &[u8], transaction: &Transaction) -> Option<SocketAddr> {
    if answer.len() < HEADER
        || answer[..2] != BINDING_SUCCESS
        || answer[COOKIE_AT..TRANSACTION_AT] != COOKIE
        || answer[TRANSACTION_AT..HEADER] != transaction[..]
    {
        return None;
    }
    let length = usize::from(u16::from_be_bytes([answer[2], answer[3]]));
    let attributes = answer.get(HEADER..HEADER + length)?;
    let mut plain = None;
    let mut at = 0;
    while at + ATTRIBUTE_HEADER <= attributes.len() {
        let kind = u16::from_be_bytes([attributes[at], attributes[at + 1]]);
        let size = usize::from(u16::from_be_bytes([attributes[at + 2], attributes[at + 3]]));
        let value = attributes.get(at + ATTRIBUTE_HEADER..at + ATTRIBUTE_HEADER + size)?;
        match kind {
            XOR_MAPPED_ADDRESS => return address(value, Some(transaction)),
            MAPPED_ADDRESS => plain = address(value, None),
            _ => {}
        }
        at += ATTRIBUTE_HEADER + size.div_ceil(WORD) * WORD;
    }
    plain
}

/// An address attribute's address; masked with the cookie (and for IPv6 the transaction) when
/// `masked_by` names the transaction.
fn address(value: &[u8], masked_by: Option<&Transaction>) -> Option<SocketAddr> {
    let family = *value.get(1)?;
    let mut port = u16::from_be_bytes([*value.get(2)?, *value.get(3)?]);
    let mut mask = [0u8; V6_BYTES];
    if let Some(transaction) = masked_by {
        port ^= u16::from_be_bytes([COOKIE[0], COOKIE[1]]);
        mask[..COOKIE.len()].copy_from_slice(&COOKIE);
        mask[COOKIE.len()..].copy_from_slice(transaction);
    }
    let bytes = value.get(ADDRESS_HEAD..)?;
    let ip = match family {
        FAMILY_V4 if bytes.len() == V4_BYTES => {
            let mut octets = [0u8; V4_BYTES];
            for (index, octet) in octets.iter_mut().enumerate() {
                *octet = bytes[index] ^ mask[index];
            }
            IpAddr::V4(Ipv4Addr::from(octets))
        }
        FAMILY_V6 if bytes.len() == V6_BYTES => {
            let mut octets = [0u8; V6_BYTES];
            for (index, octet) in octets.iter_mut().enumerate() {
                *octet = bytes[index] ^ mask[index];
            }
            IpAddr::V6(Ipv6Addr::from(octets))
        }
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

/// A Binding success answer naming `seen` (XOR-MAPPED-ADDRESS): what a STUN server sends. For
/// tests and for test servers.
pub fn answer(transaction: &Transaction, seen: SocketAddr) -> Vec<u8> {
    let mut mask = [0u8; V6_BYTES];
    mask[..COOKIE.len()].copy_from_slice(&COOKIE);
    mask[COOKIE.len()..].copy_from_slice(transaction);
    let (family, octets): (u8, Vec<u8>) = match seen.ip() {
        IpAddr::V4(ip) => (FAMILY_V4, ip.octets().to_vec()),
        IpAddr::V6(ip) => (FAMILY_V6, ip.octets().to_vec()),
    };
    let port = seen.port() ^ u16::from_be_bytes([COOKIE[0], COOKIE[1]]);
    let mut value = vec![0, family];
    value.extend_from_slice(&port.to_be_bytes());
    value.extend(octets.iter().zip(mask).map(|(octet, mask)| octet ^ mask));
    let mut message = Vec::with_capacity(HEADER + ATTRIBUTE_HEADER + value.len());
    message.extend_from_slice(&BINDING_SUCCESS);
    let length = u16::try_from(ATTRIBUTE_HEADER + value.len()).unwrap_or(u16::MAX);
    message.extend_from_slice(&length.to_be_bytes());
    message.extend_from_slice(&COOKIE);
    message.extend_from_slice(transaction);
    message.extend_from_slice(&XOR_MAPPED_ADDRESS.to_be_bytes());
    let size = u16::try_from(value.len()).unwrap_or(u16::MAX);
    message.extend_from_slice(&size.to_be_bytes());
    message.extend_from_slice(&value);
    message
}

/// The transaction id of a Binding request, if `datagram` is one (for test servers).
pub fn requested(datagram: &[u8]) -> Option<Transaction> {
    if datagram.len() < HEADER
        || datagram[..2] != BINDING_REQUEST
        || datagram[COOKIE_AT..TRANSACTION_AT] != COOKIE
    {
        return None;
    }
    datagram[TRANSACTION_AT..HEADER].try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRANSACTION: Transaction = [
        0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
    ];

    #[test]
    fn a_request_is_a_bare_binding_request_beside_quic() {
        let message = request(&TRANSACTION);
        assert_eq!(&message[..4], &[0x00, 0x01, 0x00, 0x00]);
        assert_eq!(&message[4..8], &COOKIE);
        assert_eq!(requested(&message), Some(TRANSACTION));
        assert!(is_beside_quic(&message));
        assert!(is_beside_quic(KNOCK) && is_knock(KNOCK) && requested(KNOCK).is_none());
        // Every QUIC packet has the long-header or the fixed bit.
        assert!(!is_beside_quic(&[0xc0, 0, 0, 0, 1]) && !is_beside_quic(&[0x40, 1, 2]));
        assert!(!is_beside_quic(&[]));
    }

    #[test]
    fn an_answer_written_by_hand_names_its_address() {
        // 192.0.2.1:32853 (RFC 8489's sample address): the port 0x8055 masked to 0xa147, the
        // address c0 00 02 01 masked to e1 12 a6 43.
        let mut answer = vec![0x01, 0x01, 0x00, 0x0c];
        answer.extend_from_slice(&COOKIE);
        answer.extend_from_slice(&TRANSACTION);
        answer.extend_from_slice(&[0x00, 0x20, 0x00, 0x08, 0x00, 0x01, 0xa1, 0x47]);
        answer.extend_from_slice(&[0xe1, 0x12, 0xa6, 0x43]);
        let seen = "192.0.2.1:32853".parse().unwrap();
        assert_eq!(outside_address(&answer, &TRANSACTION), Some(seen));
        // Another transaction's answer, or a cut one, names nothing.
        let mut other = TRANSACTION;
        other[0] ^= 1;
        assert_eq!(outside_address(&answer, &other), None);
        assert_eq!(
            outside_address(&answer[..answer.len() - 1], &TRANSACTION),
            None
        );
    }

    #[test]
    fn answers_name_ipv4_and_ipv6_addresses_and_the_plain_attribute_too() {
        for seen in ["203.0.113.9:46060", "[2001:db8::7]:5000"] {
            let seen: SocketAddr = seen.parse().unwrap();
            assert_eq!(
                outside_address(&answer(&TRANSACTION, seen), &TRANSACTION),
                Some(seen)
            );
        }
        // An older server's MAPPED-ADDRESS, after an unknown attribute with padding.
        let mut plain = vec![0x01, 0x01, 0x00, 0x14];
        plain.extend_from_slice(&COOKIE);
        plain.extend_from_slice(&TRANSACTION);
        plain.extend_from_slice(&[0x80, 0x22, 0x00, 0x03, b'a', b'b', b'c', 0x00]);
        plain.extend_from_slice(&[0x00, 0x01, 0x00, 0x08, 0x00, 0x01, 0x1f, 0x90, 10, 0, 0, 7]);
        assert_eq!(
            outside_address(&plain, &TRANSACTION),
            Some("10.0.0.7:8080".parse().unwrap())
        );
    }
}

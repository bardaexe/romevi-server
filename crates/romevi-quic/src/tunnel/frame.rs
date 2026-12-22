// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sealing and opening one tunnel frame (the layout in [`super`]).

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    ops::Range,
};

use chacha20poly1305::{
    ChaCha20Poly1305, KeyInit, Nonce, Tag,
    aead::{AeadInPlace, generic_array::GenericArray},
};

use super::{Frame, Key, Kind, MARK};

/// The counter's bytes after the mark.
const COUNTER_BYTES: usize = 8;
/// The mark and the counter: the frame's clear head, also its AAD.
const HEAD: usize = 1 + COUNTER_BYTES;
/// The sealed flags byte.
const FLAGS_BYTES: usize = 1;
/// The bytes of an IPv4 and of an IPv6 player address.
const V4_BYTES: usize = 4;
const V6_BYTES: usize = 16;
/// The player's port.
const PORT_BYTES: usize = 2;
/// ChaCha20-Poly1305's tag.
const TAG_BYTES: usize = 16;
/// The nonce's leading zero bytes; the counter fills the rest (RFC 8439's 96-bit nonce).
const NONCE_ZEROS: usize = 4;

/// Flags bits 0 and 1: the kind.
const KIND_MASK: u8 = 0b0000_0011;
const KIND_PACKET: u8 = 0;
const KIND_PING: u8 = 1;
const KIND_PONG: u8 = 2;
/// Flags bit 2: the player's address is IPv6.
const FLAG_V6: u8 = 0b0000_0100;
/// Flags bit 3: the packet belongs to a connection whose handshake finished.
const FLAG_VERIFIED: u8 = 0b0000_1000;
/// Every bit a frame may set; any other set bit refuses it.
const KNOWN_FLAGS: u8 = KIND_MASK | FLAG_V6 | FLAG_VERIFIED;

/// Why a frame was not opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Shorter than the smallest frame, or not starting with the mark.
    Malformed,
    /// The tag does not match: another key, another direction, or a changed byte.
    Tag,
    /// A reserved flag is set or the kind is unknown.
    Flags,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Malformed => "not a tunnel frame",
            Self::Tag => "the frame is not authentic",
            Self::Flags => "the frame has unknown flags",
        })
    }
}

impl std::error::Error for Refused {}

/// A frame opened in place: its fields, and where its payload is in the datagram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub counter: u64,
    pub kind: Kind,
    pub verified: bool,
    /// The player's address (none for pings and pongs).
    pub player: Option<SocketAddr>,
    /// The payload's bytes in the datagram given to [`open`].
    pub payload: Range<usize>,
}

fn cipher(key: &Key) -> ChaCha20Poly1305 {
    ChaCha20Poly1305::new(GenericArray::from_slice(key.bytes()))
}

fn nonce(counter: u64) -> Nonce {
    let mut nonce = [0u8; NONCE_ZEROS + COUNTER_BYTES];
    nonce[NONCE_ZEROS..].copy_from_slice(&counter.to_be_bytes());
    Nonce::from(nonce)
}

/// Seals `frame` under `key` with `counter` (never used twice with one key) into `out`,
/// replacing what it held.
pub fn seal(key: &Key, counter: u64, frame: &Frame<'_>, out: &mut Vec<u8>) {
    let player = frame.player.filter(|_| frame.kind == Kind::Packet);
    let mut flags = match frame.kind {
        Kind::Packet => KIND_PACKET,
        Kind::Ping => KIND_PING,
        Kind::Pong => KIND_PONG,
    };
    if frame.verified {
        flags |= FLAG_VERIFIED;
    }
    let mut bytes = [0u8; V6_BYTES];
    let address = match player.map(|player| player.ip().to_canonical()) {
        Some(IpAddr::V6(v6)) => {
            flags |= FLAG_V6;
            bytes = v6.octets();
            &bytes[..]
        }
        Some(IpAddr::V4(v4)) => {
            bytes[..V4_BYTES].copy_from_slice(&v4.octets());
            &bytes[..V4_BYTES]
        }
        None => &bytes[..V4_BYTES],
    };
    let port = player.map_or(0, |player| player.port());
    seal_raw(key, counter, (flags, address, port), frame.payload, out);
}

/// Seals a frame of these flags, address bytes and port.
pub(super) fn seal_raw(
    key: &Key,
    counter: u64,
    (flags, address, port): (u8, &[u8], u16),
    payload: &[u8],
    out: &mut Vec<u8>,
) {
    out.clear();
    out.push(MARK);
    out.extend_from_slice(&counter.to_be_bytes());
    out.push(flags);
    out.extend_from_slice(address);
    out.extend_from_slice(&port.to_be_bytes());
    out.extend_from_slice(payload);
    let (head, body) = out.split_at_mut(HEAD);
    let tag = cipher(key)
        .encrypt_in_place_detached(&nonce(counter), head, body)
        .expect("a frame is far below ChaCha20-Poly1305's length limit");
    out.extend_from_slice(&tag);
}

/// Opens a frame under `key`, decrypting it in place. The counter is not checked against
/// replays here: that is the caller's [`super::Window`].
pub fn open(key: &Key, datagram: &mut [u8]) -> Result<Opened, Refused> {
    let smallest = HEAD + FLAGS_BYTES + V4_BYTES + PORT_BYTES + TAG_BYTES;
    if datagram.len() < smallest || datagram[0] != MARK {
        return Err(Refused::Malformed);
    }
    let counter = u64::from_be_bytes(
        datagram[1..HEAD]
            .try_into()
            .expect("the head holds the counter"),
    );
    let tag_at = datagram.len() - TAG_BYTES;
    let tag = Tag::clone_from_slice(&datagram[tag_at..]);
    let (head, rest) = datagram[..tag_at].split_at_mut(HEAD);
    cipher(key)
        .decrypt_in_place_detached(&nonce(counter), head, rest, &tag)
        .map_err(|_| Refused::Tag)?;
    let flags = rest[0];
    if flags & !KNOWN_FLAGS != 0 {
        return Err(Refused::Flags);
    }
    let kind = match flags & KIND_MASK {
        KIND_PACKET => Kind::Packet,
        KIND_PING => Kind::Ping,
        KIND_PONG => Kind::Pong,
        _ => return Err(Refused::Flags),
    };
    let address_bytes = if flags & FLAG_V6 != 0 {
        V6_BYTES
    } else {
        V4_BYTES
    };
    let payload_at = HEAD + FLAGS_BYTES + address_bytes + PORT_BYTES;
    if payload_at > tag_at {
        return Err(Refused::Malformed);
    }
    let address = &rest[FLAGS_BYTES..FLAGS_BYTES + address_bytes];
    let ip = match <[u8; V6_BYTES]>::try_from(address) {
        Ok(v6) => IpAddr::V6(Ipv6Addr::from(v6)),
        Err(_) => IpAddr::V4(Ipv4Addr::from(
            <[u8; V4_BYTES]>::try_from(address).expect("four bytes"),
        )),
    };
    let port_at = FLAGS_BYTES + address_bytes;
    let port = u16::from_be_bytes([rest[port_at], rest[port_at + 1]]);
    Ok(Opened {
        counter,
        kind,
        verified: flags & FLAG_VERIFIED != 0,
        player: (kind == Kind::Packet).then_some(SocketAddr::new(ip, port)),
        payload: payload_at..tag_at,
    })
}

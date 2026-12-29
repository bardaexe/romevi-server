// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pictures resources gave one player's phone, and those of their character switcher
//! (`crate::world::gameui::switcher`), each a set of its own. A game keeps a picture under its name for as
//! long as it runs, so a picture travels under a name of its contents (the resource, its name
//! for it and its bytes), and one with new contents is another: a game holds at most
//! so many of them a connection ([`Pictures::with_room_for`]).

use std::collections::{BTreeMap, BTreeSet};

use romevi_session::phone::{MAX_PICTURE_BYTES, MAX_PICTURE_SIDE, MAX_PICTURES, Picture};

use super::{LIMIT, NOT_PNG, Refused, TOO_LARGE};

/// The bytes every PNG starts with.
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
/// Where a PNG's first chunk (its header, `IHDR`) has its name, width and height.
const HEADER_NAME: std::ops::Range<usize> = 12..16;
const WIDTH: std::ops::Range<usize> = 16..20;
const HEIGHT: std::ops::Range<usize> = 20..24;
/// FNV-1a, 64 bits: the start and the prime.
const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01B3;

#[derive(Debug)]
pub(crate) struct Pictures {
    /// The most a game holds of them.
    room: usize,
    /// (resource, its name) -> the name the game knows it by.
    named: BTreeMap<(String, String), String>,
    /// The game's name -> the PNG, for as long as a resource names it.
    bytes: BTreeMap<String, Vec<u8>>,
    /// The game's names sent on this connection.
    sent: BTreeSet<String>,
}

impl Default for Pictures {
    fn default() -> Self {
        Self::with_room_for(MAX_PICTURES)
    }
}

/// A PNG's width and height, when `png` is one.
pub(super) fn size(png: &[u8]) -> Option<(u32, u32)> {
    let read = |range: std::ops::Range<usize>| {
        png.get(range)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_be_bytes)
    };
    if !png.starts_with(&SIGNATURE) || png.get(HEADER_NAME) != Some(b"IHDR".as_slice()) {
        return None;
    }
    Some((read(WIDTH)?, read(HEIGHT)?))
}

/// The name a game knows a picture by: of its resource, its name and its bytes.
pub(super) fn wire_name(resource: &str, name: &str, png: &[u8]) -> String {
    let mut hash = FNV_OFFSET;
    for byte in resource
        .bytes()
        .chain([0])
        .chain(name.bytes())
        .chain([0])
        .chain(png.iter().copied())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

impl Pictures {
    pub(crate) const fn with_room_for(room: usize) -> Self {
        Self {
            room,
            named: BTreeMap::new(),
            bytes: BTreeMap::new(),
            sent: BTreeSet::new(),
        }
    }

    /// Picture `name` of `resource` is `png` now.
    pub(crate) fn set(&mut self, resource: &str, name: &str, png: &[u8]) -> Result<(), Refused> {
        let (width, height) = size(png).ok_or(NOT_PNG)?;
        let sides = 1..=MAX_PICTURE_SIDE;
        if png.len() > MAX_PICTURE_BYTES || !sides.contains(&width) || !sides.contains(&height) {
            return Err(TOO_LARGE);
        }
        let wire = wire_name(resource, name, png);
        let key = (resource.to_owned(), name.to_owned());
        if self.named.get(&key) == Some(&wire) {
            return Ok(());
        }
        // The game keeps what it was sent for the connection: those and the ones still to go.
        let waiting = self
            .bytes
            .keys()
            .filter(|w| !self.sent.contains(*w))
            .count();
        let known = self.sent.contains(&wire) || self.bytes.contains_key(&wire);
        if !known && self.sent.len() + waiting >= self.room {
            return Err(LIMIT);
        }
        self.named.insert(key, wire.clone());
        self.bytes.insert(wire, png.to_vec());
        self.forget_unnamed();
        Ok(())
    }

    /// The game's name for picture `name` of `resource`, when it has one.
    pub(crate) fn wire_name(&self, resource: &str, name: &str) -> Option<String> {
        self.named
            .get(&(resource.to_owned(), name.to_owned()))
            .cloned()
    }

    /// The pictures not sent yet on this connection; they count as sent now.
    pub(crate) fn take_unsent(&mut self) -> Vec<Picture> {
        let mut out = Vec::new();
        for (wire, png) in &self.bytes {
            if self.sent.len() >= self.room {
                break;
            }
            if self.sent.insert(wire.clone()) {
                out.push(super::picture(wire.clone(), png));
            }
        }
        out
    }

    /// A new connection: every picture goes again.
    pub(crate) fn unsent(&mut self) {
        self.sent.clear();
    }

    /// `resource` no longer has a picture `name`.
    pub(crate) fn remove(&mut self, resource: &str, name: &str) {
        let key = (resource.to_owned(), name.to_owned());
        if self.named.remove(&key).is_some() {
            self.forget_unnamed();
        }
    }

    /// Resource `name` stopped: its pictures go.
    pub(super) fn stopped(&mut self, name: &str) {
        self.named.retain(|(resource, _), _| resource != name);
        self.forget_unnamed();
    }

    fn forget_unnamed(&mut self) {
        let named: BTreeSet<&String> = self.named.values().collect();
        self.bytes.retain(|wire, _| named.contains(wire));
    }
}

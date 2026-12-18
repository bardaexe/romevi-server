// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Body poses as datagrams, the [`BODY_POSE`] lane. Each pose stands alone in one datagram, with
//! the 8-byte header of [`crate::datagram`]:
//!
//! - **Up** (a game's own pose): flags 0, the pose's number in the sequence field (from 1, one
//!   more for each pose this game sends), part 0 of 1, then the pose ([`super::BodyPose`]).
//! - **Down** (another player's, from the server): flags 1, the number its sender gave it, part
//!   0 of 1, then the sender's player number ([`SENDER_BYTES`], a `u32`) and the pose as it came.
//!
//! Nothing answers a pose and nothing is sent again: a lost one is replaced by the next. A game
//! keeps the newest pose of each player ([`Inbox`]); an older number that arrives late is
//! dropped, unless what it would replace is older than [`RESTART_AFTER`] (the sender's game
//! started its count again).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::datagram::{self, BODY_POSE, Packet};
use crate::{Error, PlayerId};

/// The sender's player number before a relayed pose.
pub const SENDER_BYTES: usize = 4;
/// A sender heard from no longer than this ago keeps its count: an older number is late.
pub const RESTART_AFTER: Duration = Duration::from_secs(1);
/// The most players whose poses wait to be taken.
const MAX_WAITING: usize = 256;

/// A game's own pose as a datagram, numbered `sequence`.
pub fn up(sequence: u32, pose: &[u8]) -> Result<Vec<u8>, Error> {
    datagram::encode(&Packet {
        lane: BODY_POSE,
        response: false,
        sequence,
        part: 0,
        count: 1,
        payload: pose,
    })
}

/// Player `sender`'s pose, numbered `sequence` by its game, as the server passes it on.
pub fn down(sender: PlayerId, sequence: u32, pose: &[u8]) -> Result<Vec<u8>, Error> {
    let number = u32::try_from(sender.get()).map_err(|_| Error::BadFrame)?;
    let mut payload = Vec::with_capacity(SENDER_BYTES + pose.len());
    payload.extend_from_slice(&number.to_le_bytes());
    payload.extend_from_slice(pose);
    datagram::encode(&Packet {
        lane: BODY_POSE,
        response: true,
        sequence,
        part: 0,
        count: 1,
        payload: &payload,
    })
}

/// A game's own pose, as the server reads it: its number and its bytes. Not one: none.
pub fn read_up<'a>(packet: &Packet<'a>) -> Option<(u32, &'a [u8])> {
    (packet.lane == BODY_POSE
        && !packet.response
        && packet.count == 1
        && !packet.payload.is_empty())
    .then_some((packet.sequence, packet.payload))
}

/// A pose the server passed on, as a game reads it: whose, its number and its bytes.
pub fn read_down<'a>(packet: &Packet<'a>) -> Option<(PlayerId, u32, &'a [u8])> {
    if packet.lane != BODY_POSE || !packet.response || packet.count != 1 {
        return None;
    }
    let (sender, pose) = packet.payload.split_at_checked(SENDER_BYTES)?;
    let number = u32::from_le_bytes(sender.try_into().ok()?);
    (number != 0 && !pose.is_empty()).then_some((
        PlayerId::new(u64::from(number)),
        packet.sequence,
        pose,
    ))
}

/// One player's newest pose as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrived {
    pub sender: PlayerId,
    pub sequence: u32,
    pub pose: Vec<u8>,
}

/// The newest number heard from a player, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Heard {
    sequence: u32,
    at: Instant,
}

/// A game's side of the lane: the newest pose of each player, kept until taken.
#[derive(Debug, Default)]
pub struct Inbox {
    heard: BTreeMap<PlayerId, Heard>,
    waiting: BTreeMap<PlayerId, Arrived>,
}

impl Inbox {
    /// A datagram of the lane that arrived at `now`; anything that is not a pose the server
    /// passed on, or is older than one heard from the same player, is ignored.
    pub fn incoming(&mut self, bytes: &[u8], now: Instant) {
        let Ok(packet) = datagram::decode(bytes) else {
            return;
        };
        let Some((sender, sequence, pose)) = read_down(&packet) else {
            return;
        };
        let heard = self
            .heard
            .get(&sender)
            .map(|heard| (heard.sequence, heard.at));
        if !newer(heard, sequence, now) {
            return;
        }
        self.heard.insert(sender, Heard { sequence, at: now });
        if !self.waiting.contains_key(&sender) && self.waiting.len() >= MAX_WAITING {
            return;
        }
        self.waiting.insert(
            sender,
            Arrived {
                sender,
                sequence,
                pose: pose.to_vec(),
            },
        );
        self.heard
            .retain(|_, heard| now.saturating_duration_since(heard.at) <= RESTART_AFTER);
    }

    /// The poses that came since the last call, one (the newest) per player.
    pub fn take(&mut self) -> Vec<Arrived> {
        std::mem::take(&mut self.waiting).into_values().collect()
    }

    /// Everything forgotten: the connection was made anew.
    pub fn clear(&mut self) {
        self.heard.clear();
        self.waiting.clear();
    }
}

/// Whether pose `sequence` is newer than what was `heard` from its sender, at `now`.
pub fn newer(heard: Option<(u32, Instant)>, sequence: u32, now: Instant) -> bool {
    match heard {
        None => true,
        Some((last, at)) => sequence > last || now.saturating_duration_since(at) > RESTART_AFTER,
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who hears whom: the voice relay's routing, apart from streams and clocks (the caller says
//! what time it is, so tests can move it).
//!
//! Each request first brings the roster of players with a server-accepted position. A
//! speaker's packet goes into the queue of every other player near it (same world, same
//! routing bucket, within the radius), and each request takes the oldest few packets waiting
//! for the one asking.
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

use romevi_voice::{
    VoiceError,
    packet::{MAX_PER_REPLY, Packet, Received, is_newer, reply},
};

/// Players the relay follows at once.
const MAX_TRACKED: usize = 64;
/// How far from the origin a position may be, in metres, on any axis.
const MAX_COORDINATE: f32 = 100_000.0;
/// The longest request line.
const MAX_REQUEST: usize = 2048;
/// Packets a speaker may send in any one second.
const MAX_PER_SECOND: usize = 30;
/// Packets waiting for one listener; one more pushes out the oldest.
const MAX_QUEUED: usize = 12;
/// How long a packet waits for its listener before it is too late to play.
const FRESH: Duration = Duration::from_millis(500);
/// The window [`MAX_PER_SECOND`] counts in.
const RATE_WINDOW: Duration = Duration::from_secs(1);

/// One player as the relay sees them: where the server last accepted them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Presence {
    pub(crate) id: u64,
    /// Metres.
    pub(crate) position: [f32; 3],
    /// The world epoch they are loaded in.
    pub(crate) world: u64,
    /// Their routing bucket.
    pub(crate) bucket: u32,
}

impl Presence {
    fn usable(&self) -> bool {
        self.id != 0
            && self
                .position
                .iter()
                .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
    }
}

/// A packet waiting for a listener.
struct Queued {
    at: Instant,
    speaker: u64,
    packet: Packet,
}

/// What the relay keeps for a player while they are in the roster.
struct Member {
    presence: Presence,
    /// The sequence of the last packet taken from them.
    last: Option<u32>,
    /// When their recent packets were taken, oldest first.
    sent: VecDeque<Instant>,
    /// Packets waiting for them, oldest first.
    queue: VecDeque<Queued>,
}

impl Member {
    fn fresh(presence: Presence) -> Self {
        Self {
            presence,
            last: None,
            sent: VecDeque::new(),
            queue: VecDeque::new(),
        }
    }
}

/// The voice relay.
pub struct Relay {
    radius: f32,
    members: BTreeMap<u64, Member>,
}

fn check_radius(radius: f32) -> Result<f32, VoiceError> {
    if radius.is_finite() && crate::config::VOICE_RADIUS.contains(&radius) {
        Ok(radius)
    } else {
        Err(VoiceError::Position)
    }
}

/// Same world, same bucket, and no farther apart than `radius`.
fn near(a: &Presence, b: &Presence, radius: f32) -> bool {
    let squared: f32 = a
        .position
        .iter()
        .zip(&b.position)
        .map(|(p, q)| (p - q) * (p - q))
        .sum();
    a.world == b.world && a.bucket == b.bucket && squared.sqrt() <= radius
}

impl Relay {
    /// A relay that carries voices `radius` metres (1 to 100).
    pub fn new(radius: f32) -> Result<Self, VoiceError> {
        Ok(Self {
            radius: check_radius(radius)?,
            members: BTreeMap::new(),
        })
    }

    /// How far voices carry, in metres.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Carry voices `radius` metres from now on; out of range leaves it as it was.
    pub fn set_radius(&mut self, radius: f32) -> Result<(), VoiceError> {
        self.radius = check_radius(radius)?;
        Ok(())
    }

    /// The players now, in player-id order. A player new to it, or one who changed world or
    /// bucket, starts afresh; one no longer in it is forgotten.
    pub(crate) fn update(&mut self, roster: &[Presence]) {
        let mut members = BTreeMap::new();
        for presence in roster.iter().take(MAX_TRACKED).filter(|p| p.usable()) {
            let member = match self.members.remove(&presence.id) {
                Some(mut member)
                    if member.presence.world == presence.world
                        && member.presence.bucket == presence.bucket =>
                {
                    member.presence = *presence;
                    member
                }
                _ => Member::fresh(*presence),
            };
            members.insert(presence.id, member);
        }
        self.members = members;
    }

    /// Answers `line` from `speaker` at `now`: takes the packet it carries (if any) and hands
    /// over the packets waiting for the speaker.
    pub(crate) fn answer(
        &mut self,
        speaker: u64,
        line: &str,
        now: Instant,
    ) -> Result<String, VoiceError> {
        let Some(member) = self.members.get(&speaker) else {
            return Err(VoiceError::Position);
        };
        let from = member.presence;
        if line.len() > MAX_REQUEST {
            return Err(VoiceError::Frame);
        }
        let fields: Vec<&str> = line.split_ascii_whitespace().collect();
        match fields[..] {
            ["VOICE", sequence, data] => {
                let packet = Packet::parse(sequence, data)?;
                self.take(speaker, packet, now)?;
            }
            ["VOICES"] => {}
            _ => return Err(VoiceError::Frame),
        }
        // What waits for the speaker plays only while it is fresh and its own speaker is still
        // in the roster and near: moving apart, or a change of world or bucket, drops it.
        let audible: Vec<u64> = self
            .members
            .values()
            .filter(|m| near(&m.presence, &from, self.radius))
            .map(|m| m.presence.id)
            .collect();
        let Some(member) = self.members.get_mut(&speaker) else {
            return Err(VoiceError::Position);
        };
        member.queue.retain(|queued| {
            now.saturating_duration_since(queued.at) <= FRESH
                && audible.binary_search(&queued.speaker).is_ok()
        });
        let count = member.queue.len().min(MAX_PER_REPLY);
        let entries: Vec<Received> = member
            .queue
            .drain(..count)
            .map(|q| Received {
                speaker: q.speaker,
                packet: q.packet,
            })
            .collect();
        Ok(reply(&entries))
    }

    /// Takes a speaker's packet, within its rate and in order, into the queue of everyone near.
    fn take(&mut self, speaker: u64, packet: Packet, now: Instant) -> Result<(), VoiceError> {
        let radius = self.radius;
        let Some(member) = self.members.get_mut(&speaker) else {
            return Err(VoiceError::Position);
        };
        while member
            .sent
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RATE_WINDOW)
        {
            member.sent.pop_front();
        }
        if member.sent.len() >= MAX_PER_SECOND {
            return Err(VoiceError::Rate);
        }
        if member
            .last
            .is_some_and(|last| !is_newer(last, packet.sequence()))
        {
            return Err(VoiceError::Sequence);
        }
        member.sent.push_back(now);
        member.last = Some(packet.sequence());
        let from = member.presence;
        for (id, listener) in &mut self.members {
            if *id == speaker || !near(&listener.presence, &from, radius) {
                continue;
            }
            if listener.queue.len() >= MAX_QUEUED {
                listener.queue.pop_front();
            }
            listener.queue.push_back(Queued {
                at: now,
                speaker,
                packet: packet.clone(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

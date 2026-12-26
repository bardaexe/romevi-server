// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who hears whom: the voice relay's routing, apart from connections and clocks (the caller says
//! what time it is, so tests can move it).
//!
//! Each frame a speaker sends comes with the players who may hear it, each with a position the
//! server accepted: those around the speaker and those on a channel with them.
//! The frame goes at once to every other player near the speaker (same world, same routing
//! bucket, within the speaker's range) and to the other members of each channel the speaker is
//! heard on (same world, anywhere in it). Nothing waits: a frame no one can take is gone.
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

use romevi_session::datagram::voice::Heard;
use romevi_session::voice_effect::NO_EFFECT;
use romevi_voice::{VoiceError, packet::is_newer};

use crate::world::voice::Talk;

/// Players the relay follows at once: every player a server can seat.
const MAX_TRACKED: usize = romevi_session::PLAYER_CEILING;
/// How far from the origin a position may be, in metres, on any axis.
const MAX_COORDINATE: f32 = 100_000.0;
/// Frames a speaker may send in any one second (a frame is 40 ms: 25 a second).
const MAX_PER_SECOND: usize = 30;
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

/// What the relay keeps for a speaker until they leave.
struct Speaker {
    /// The connection they speak on: a game that came back counts its frames from the start.
    connection: u64,
    world: u64,
    bucket: u32,
    /// The sequence of the last frame taken from them.
    last: Option<u32>,
    /// When their recent frames were taken, oldest first.
    sent: VecDeque<Instant>,
}

impl Speaker {
    /// One nobody heard yet, on `connection`.
    fn silent(connection: u64) -> Self {
        Self {
            connection,
            world: 0,
            bucket: 0,
            last: None,
            sent: VecDeque::new(),
        }
    }

    fn fresh(from: &Presence, connection: u64) -> Self {
        Self {
            world: from.world,
            bucket: from.bucket,
            ..Self::silent(connection)
        }
    }
}

/// The voice relay.
pub struct Relay {
    /// How far a voice carries when its player has no range of their own (`voice_radius`).
    radius: f32,
    /// Ranges, players' ranges and channels, as scripts set them.
    pub(crate) talk: Talk,
    speakers: BTreeMap<u64, Speaker>,
    /// What had changed when those who left were last forgotten.
    kept_at: Option<u64>,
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
    /// A relay whose voices carry `radius` metres (1 to 100) unless given a range.
    pub fn new(radius: f32) -> Result<Self, VoiceError> {
        Ok(Self {
            radius: check_radius(radius)?,
            talk: Talk::default(),
            speakers: BTreeMap::new(),
            kept_at: None,
        })
    }

    /// How far voices without a range of their own carry, in metres.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Carry voices `radius` metres from now on; out of range leaves it as it was.
    pub fn set_radius(&mut self, radius: f32) -> Result<(), VoiceError> {
        self.radius = check_radius(radius)?;
        Ok(())
    }

    /// `speaker` speaks on `connection`. On another than before they start afresh.
    pub(crate) fn follow(&mut self, speaker: u64, connection: u64) {
        let known = self
            .speakers
            .entry(speaker)
            .or_insert_with(|| Speaker::silent(connection));
        if known.connection != connection {
            *known = Speaker::silent(connection);
        }
    }

    /// Forgets the speakers who left (`seated` says no), once for each count `at` of what
    /// changed ([`crate::world::World::whereabouts`]).
    pub(crate) fn keep(&mut self, at: u64, seated: impl Fn(u64) -> bool) {
        if self.kept_at != Some(at) {
            self.kept_at = Some(at);
            self.speakers.retain(|id, _| seated(*id));
        }
    }

    /// Who hears frame `sequence` of `speaker` at `now`, the players being `roster` (in id
    /// order), and how: each listener once, near before on a channel. Refused when the speaker
    /// has no usable position, is past the rate, or sent a frame not newer than their last.
    pub(crate) fn route(
        &mut self,
        speaker: u64,
        sequence: u32,
        roster: &[Presence],
        now: Instant,
    ) -> Result<Vec<(u64, Heard)>, VoiceError> {
        let tracked: Vec<&Presence> = roster
            .iter()
            .take(MAX_TRACKED)
            .filter(|p| p.usable())
            .collect();
        let Some(from) = tracked.iter().find(|p| p.id == speaker).copied() else {
            return Err(VoiceError::Position);
        };
        self.take(from, sequence, now)?;
        let range = self.talk.reach(speaker, self.radius);
        let on_channel = self.talk.channel_listeners(speaker);
        let listeners = tracked
            .iter()
            .filter(|listener| listener.id != speaker && !self.talk.muted(listener.id, speaker))
            .filter_map(|listener| {
                if near(listener, from, range) {
                    Some((
                        listener.id,
                        Heard::Near {
                            range,
                            at: from.position,
                        },
                    ))
                } else if listener.world == from.world && on_channel.contains(&listener.id) {
                    Some((listener.id, Heard::Channel))
                } else {
                    None
                }
            })
            .collect();
        Ok(listeners)
    }

    /// How loud `listener` hears `speaker`'s frame, in percent: near, their pair volume; on a
    /// channel, that times the loudest shared channel's volume for them, over 100.
    pub(crate) fn volume(&self, listener: u64, speaker: u64, how: &Heard) -> u8 {
        match how {
            Heard::Near { .. } => self.talk.volume(listener, speaker),
            Heard::Channel => self.talk.channel_hearing(listener, speaker),
        }
    }

    /// The id of the effect `listener` hears `speaker`'s frame through; `NO_EFFECT` without a
    /// lookup while resources defined none.
    pub(crate) fn effect(&self, listener: u64, speaker: u64, how: &Heard) -> u8 {
        if self.talk.effects.is_empty() {
            return NO_EFFECT;
        }
        match how {
            Heard::Near { .. } => self.talk.effects.heard_near(listener, speaker),
            Heard::Channel => self.talk.channel_effect(listener, speaker),
        }
    }

    /// Counts a frame of `from`, within the rate and in order. A speaker new to the relay, or
    /// one who changed world or bucket, starts afresh.
    fn take(&mut self, from: &Presence, sequence: u32, now: Instant) -> Result<(), VoiceError> {
        let speaker = self
            .speakers
            .entry(from.id)
            .or_insert_with(|| Speaker::fresh(from, 0));
        if speaker.world != from.world || speaker.bucket != from.bucket {
            *speaker = Speaker::fresh(from, speaker.connection);
        }
        while speaker
            .sent
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RATE_WINDOW)
        {
            speaker.sent.pop_front();
        }
        if speaker.sent.len() >= MAX_PER_SECOND {
            return Err(VoiceError::Rate);
        }
        if speaker.last.is_some_and(|last| !is_newer(last, sequence)) {
            return Err(VoiceError::Sequence);
        }
        speaker.sent.push_back(now);
        speaker.last = Some(sequence);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

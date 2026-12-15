// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Server routing policy. Only trusted, accepted world positions enter this API.
use romevi_voice::{
    VoiceError,
    packet::{Packet, Received},
};
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

const MAX_PLAYERS: usize = 64;
const MAX_RATE: usize = 30;
const MAX_QUEUED: usize = 12;
const FRESH: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug)]
pub struct Presence {
    pub id: u64,
    pub position: [f32; 3],
    pub world: u64,
    /// The routing bucket: voices carry only within one.
    pub bucket: u32,
}

#[derive(Default)]
struct State {
    recent: VecDeque<Instant>,
    sequence: Option<u32>,
    queue: VecDeque<(Instant, Received)>,
}

pub struct Relay {
    radius: f32,
    roster: BTreeMap<u64, Presence>,
    states: BTreeMap<u64, State>,
}

impl Relay {
    pub fn new(radius: f32) -> Result<Self, VoiceError> {
        if !radius.is_finite() || !(1.0..=100.0).contains(&radius) {
            return Err(VoiceError::Position);
        }
        Ok(Self {
            radius,
            roster: BTreeMap::new(),
            states: BTreeMap::new(),
        })
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// How far voices carry now, 1 to 100 metres.
    pub fn set_radius(&mut self, radius: f32) -> Result<(), VoiceError> {
        if !radius.is_finite() || !(1.0..=100.0).contains(&radius) {
            return Err(VoiceError::Position);
        }
        self.radius = radius;
        Ok(())
    }

    pub fn update(&mut self, players: &[Presence]) {
        let previous = std::mem::take(&mut self.roster);
        for player in players.iter().take(MAX_PLAYERS) {
            if player.id == 0
                || !player
                    .position
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 100000.0)
            {
                continue;
            }
            self.roster.insert(player.id, *player);
            if previous
                .get(&player.id)
                .is_none_or(|old| old.world != player.world || old.bucket != player.bucket)
            {
                self.states.remove(&player.id);
            }
            self.states.entry(player.id).or_default();
        }
        self.states.retain(|id, _| self.roster.contains_key(id));
    }

    pub fn answer(
        &mut self,
        speaker: u64,
        frame: &str,
        now: Instant,
    ) -> Result<String, VoiceError> {
        let from = *self.roster.get(&speaker).ok_or(VoiceError::Position)?;
        if frame.len() > 2048 {
            return Err(VoiceError::Frame);
        }
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("VOICE") => {
                let sequence = fields.next().ok_or(VoiceError::Frame)?;
                let data = fields.next().ok_or(VoiceError::Frame)?;
                if fields.next().is_some() {
                    return Err(VoiceError::Frame);
                }
                let packet = Packet::parse(sequence, data)?;
                let state = self.states.get_mut(&speaker).ok_or(VoiceError::Position)?;
                while state
                    .recent
                    .front()
                    .is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(1))
                {
                    state.recent.pop_front();
                }
                if state.recent.len() >= MAX_RATE {
                    return Err(VoiceError::Rate);
                }
                if state.sequence.is_some_and(|last| {
                    packet.sequence().wrapping_sub(last) == 0
                        || packet.sequence().wrapping_sub(last) >= (1 << 31)
                }) {
                    return Err(VoiceError::Sequence);
                }
                state.recent.push_back(now);
                state.sequence = Some(packet.sequence());
                for (id, to) in &self.roster {
                    if *id == speaker || !near(from, *to, self.radius) {
                        continue;
                    }
                    if let Some(state) = self.states.get_mut(id) {
                        if state.queue.len() == MAX_QUEUED {
                            state.queue.pop_front();
                        }
                        state.queue.push_back((
                            now,
                            Received {
                                speaker,
                                packet: packet.clone(),
                            },
                        ));
                    }
                }
            }
            Some("VOICES") if fields.next().is_none() => {}
            _ => return Err(VoiceError::Frame),
        }
        let state = self.states.get_mut(&speaker).ok_or(VoiceError::Position)?;
        state.queue.retain(|(at, audio)| {
            now.saturating_duration_since(*at) <= FRESH
                && self
                    .roster
                    .get(&audio.speaker)
                    .is_some_and(|other| near(from, *other, self.radius))
        });
        let count = state.queue.len().min(4);
        let mut reply = format!("VOICES {count}");
        for (_, audio) in state.queue.drain(..count) {
            reply.push_str(&format!(
                " {}:{}:{}",
                audio.speaker,
                audio.packet.sequence(),
                audio.packet.encoded()
            ));
        }
        Ok(reply)
    }
}

fn near(a: Presence, b: Presence, radius: f32) -> bool {
    a.world == b.world
        && a.bucket == b.bucket
        && a.position
            .iter()
            .zip(b.position)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            <= radius * radius
}

#[cfg(test)]
mod tests;

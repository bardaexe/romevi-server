// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice effects as this game plays them: the server's table ([`Table`]), and each speaker's
//! way through one ([`Chains`]).
//!
//! The server names an effect in each frame it hands on (`romevi_session::voice_effect`); the
//! mixer sends the frame through it after the decoder and before the voice is placed. The
//! playback worker must not wait: everything a chain needs is set aside when voice starts, and
//! no frame allocates. A voice without an effect never takes a chain.
use std::time::Duration;

use romevi_session::voice_effect::{MAX_EFFECTS, NO_EFFECT, VoiceEffect, VoiceEffects};

use crate::FRAME_SAMPLES;

mod chain;
mod filter;
mod reverb;
mod shape;

use chain::Chain;

/// How long after a voice's last frame its room is heard on alone: the next frame is then a
/// whole frame late, and its place would be silent.
pub const RING_AFTER: Duration = Duration::from_millis(80);
/// How long after a voice's last frame it has stopped, and the closing burst plays: long enough
/// that one or two lost frames are no stop.
pub const STOPPED_AFTER: Duration = Duration::from_millis(160);

/// How many ids a frame can carry, [`NO_EFFECT`] included.
const IDS: usize = MAX_EFFECTS as usize + 1;

/// The effects the server defined, by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table([Option<VoiceEffect>; IDS]);

impl Default for Table {
    fn default() -> Self {
        Self([None; IDS])
    }
}

impl Table {
    /// The table the server sent. An effect out of its bounds is left out (its voices play
    /// plain), the last of several with one id counts, and no more than [`MAX_EFFECTS`] are
    /// read.
    pub fn new(sent: &VoiceEffects) -> Self {
        let mut table = Self::default();
        for effect in sent.effects.iter().take(usize::from(MAX_EFFECTS)) {
            if let Ok(effect) = effect.checked() {
                table.0[usize::from(effect.id)] = Some(effect);
            }
        }
        table
    }

    /// Effect `id`; none for [`NO_EFFECT`] and for an id this game does not know (yet).
    pub fn get(&self, id: u8) -> Option<&VoiceEffect> {
        if id == NO_EFFECT {
            return None;
        }
        self.0.get(usize::from(id))?.as_ref()
    }

    /// How many effects there are.
    pub fn count(&self) -> usize {
        self.0.iter().flatten().count()
    }
}

struct Slot {
    /// Whose voice it carries.
    speaker: Option<u64>,
    chain: Chain,
}

/// The chains of the speakers heard through an effect: as many as made at the start, used again
/// and again.
pub struct Chains {
    slots: Box<[Slot]>,
    /// The frame a tail is made in.
    tail: Box<[f32]>,
}

impl Chains {
    /// Chains for `speakers` at once.
    pub fn new(speakers: usize) -> Self {
        let slot = || Slot {
            speaker: None,
            chain: Chain::new(),
        };
        Self {
            slots: std::iter::repeat_with(slot).take(speakers).collect(),
            tail: vec![0.0; FRAME_SAMPLES].into_boxed_slice(),
        }
    }

    fn slot_of(&self, speaker: u64) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.speaker == Some(speaker))
    }

    /// Whether `speaker`'s voice is in an effect, or its tail is still to play.
    pub fn holds(&self, speaker: u64) -> bool {
        self.slot_of(speaker).is_some()
    }

    /// Whether anyone's is.
    pub fn any(&self) -> bool {
        self.slots.iter().any(|slot| slot.speaker.is_some())
    }

    /// `speaker`'s next frame, in place, through `effect`. Without one the frame stays as it is,
    /// and what is left of the effect it had before plays over it. With every chain taken the
    /// voice plays plain.
    pub fn speak(&mut self, speaker: u64, effect: Option<&VoiceEffect>, frame: &mut [f32]) {
        let Some(effect) = effect else {
            if let Some(tail) = self.tail(speaker, STOPPED_AFTER) {
                for (sample, left) in frame.iter_mut().zip(tail) {
                    *sample += left;
                }
            }
            return;
        };
        let held = self.slot_of(speaker);
        let free = || self.slots.iter().position(|slot| slot.speaker.is_none());
        let Some(index) = held.or_else(free) else {
            return;
        };
        let slot = &mut self.slots[index];
        if held.is_none() {
            slot.speaker = Some(speaker);
            slot.chain.begin(speaker);
        }
        slot.chain.speak(effect, frame);
    }

    /// The next frame of what is left of `speaker`'s voice, whose last frame came `quiet` ago:
    /// the room ringing from [`RING_AFTER`], the closing burst from [`STOPPED_AFTER`]. None when
    /// there is nothing now.
    pub fn tail(&mut self, speaker: u64, quiet: Duration) -> Option<&[f32]> {
        if quiet < RING_AFTER {
            return None;
        }
        let index = self.slot_of(speaker)?;
        let slot = &mut self.slots[index];
        let played = slot.chain.tail(quiet >= STOPPED_AFTER, &mut self.tail);
        if slot.chain.is_idle() {
            slot.speaker = None;
        }
        played.then_some(&*self.tail)
    }

    /// `speaker` is no longer heard: nothing of their voice is left to play.
    pub fn release(&mut self, speaker: u64) {
        if let Some(index) = self.slot_of(speaker) {
            self.slots[index].speaker = None;
        }
    }

    /// Nobody is heard.
    pub fn release_all(&mut self) {
        for slot in &mut self.slots {
            slot.speaker = None;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice effects (protocol 33): how a voice sounds on its way to a listener, as resources define
//! it: thinner, duller, pressed, with static or an echo.
//!
//! An effect is a set of numbers for one fixed chain of stages that the listener's game runs;
//! each stage at its neutral value does nothing. The server keeps the names; a game knows an
//! effect by its id, which each relayed frame of speech carries
//! ([`crate::datagram::voice::Relayed::effect`]). Every game gets the whole table
//! ([`VoiceEffects`], the order `voiceEffects`) when its push stream opens and when a resource
//! changes it. An effect is how a voice sounds, never whether it is heard.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::Error;

/// No effect: the voice as it is.
pub const NO_EFFECT: u8 = 0;
/// The most effects a server has at once; their ids are 1 to this.
pub const MAX_EFFECTS: u8 = 64;
/// A filter that is off.
pub const FILTER_OFF: u16 = 0;
/// The corner of the filter that cuts what is below it, in hertz.
pub const HIGHPASS_HZ: RangeInclusive<u16> = 20..=8_000;
/// The corner of the filter that cuts what is above it, in hertz.
pub const LOWPASS_HZ: RangeInclusive<u16> = 100..=20_000;
/// The most of a stage that has an amount (drive, noise, squelch, reverb, room).
pub const MAX_AMOUNT: u8 = 100;
/// How long a room rings when nothing else is said, of [`MAX_AMOUNT`].
pub const DEFAULT_ROOM: u8 = 50;
/// The exponent of the fade over distance, in hundredths.
pub const FADE_HUNDREDTHS: RangeInclusive<u16> = 25..=400;
/// The fade that falls evenly to the voice's range, in hundredths.
pub const EVEN_FADE: u16 = 100;
/// The loudest an effect makes a voice, in percent.
pub const MAX_EFFECT_VOLUME: u8 = 200;
/// An effect that leaves the loudness alone, in percent.
pub const FULL_VOLUME: u8 = 100;

/// One effect: its id and the numbers of its stages, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceEffect {
    /// 1 to [`MAX_EFFECTS`]: what a relayed frame names it by.
    pub id: u8,
    /// What is below this is cut, in hertz ([`HIGHPASS_HZ`], or [`FILTER_OFF`]).
    pub highpass: u16,
    /// What is above this is cut, in hertz ([`LOWPASS_HZ`], or [`FILTER_OFF`]).
    pub lowpass: u16,
    /// Soft clipping, 0 to [`MAX_AMOUNT`].
    pub drive: u8,
    /// Static under the voice while it speaks, 0 to [`MAX_AMOUNT`].
    pub noise: u8,
    /// A click as the voice starts and a burst of static as it stops, 0 to [`MAX_AMOUNT`].
    pub squelch: u8,
    /// How much of a room's echo is mixed in, 0 to [`MAX_AMOUNT`].
    pub reverb: u8,
    /// How long that room rings, 0 to [`MAX_AMOUNT`].
    pub room: u8,
    /// The curve of the volume over distance for a voice heard near, in hundredths
    /// ([`FADE_HUNDREDTHS`]; [`EVEN_FADE`] falls evenly to the range).
    pub fade: u16,
    /// The effect's own loudness in percent, 0 to [`MAX_EFFECT_VOLUME`].
    pub volume: u8,
}

impl VoiceEffect {
    /// The effect `id` that changes nothing.
    pub const fn neutral(id: u8) -> Self {
        Self {
            id,
            highpass: FILTER_OFF,
            lowpass: FILTER_OFF,
            drive: 0,
            noise: 0,
            squelch: 0,
            reverb: 0,
            room: DEFAULT_ROOM,
            fade: EVEN_FADE,
            volume: FULL_VOLUME,
        }
    }

    /// The effect, when every number is within its bounds and the filters leave something
    /// between them. The server checks with it before it keeps an effect, a game before it
    /// plays one.
    pub fn checked(self) -> Result<Self, Error> {
        let corner = |hertz: u16, bounds: &RangeInclusive<u16>| {
            hertz == FILTER_OFF || bounds.contains(&hertz)
        };
        let amounts = [self.drive, self.noise, self.squelch, self.reverb, self.room];
        let filters_apart = self.highpass == FILTER_OFF
            || self.lowpass == FILTER_OFF
            || self.highpass < self.lowpass;
        let within = (1..=MAX_EFFECTS).contains(&self.id)
            && corner(self.highpass, &HIGHPASS_HZ)
            && corner(self.lowpass, &LOWPASS_HZ)
            && filters_apart
            && amounts.iter().all(|amount| *amount <= MAX_AMOUNT)
            && FADE_HUNDREDTHS.contains(&self.fade)
            && self.volume <= MAX_EFFECT_VOLUME;
        if within {
            Ok(self)
        } else {
            Err(Error::BadFrame)
        }
    }
}

/// The order `voiceEffects`: every effect resources defined, whole, in place of what the game
/// had. Empty when the last one went.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceEffects {
    /// In the order of their ids.
    pub effects: Vec<VoiceEffect>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change to one number of an effect.
    type Change = fn(&mut VoiceEffect);

    #[test]
    fn every_number_is_taken_at_its_bounds_and_refused_past_them() {
        let with = |change: Change| {
            let mut effect = VoiceEffect::neutral(1);
            change(&mut effect);
            effect.checked().is_ok()
        };
        let taken: [Change; 17] = [
            |_| {},
            |e| e.id = MAX_EFFECTS,
            |e| e.highpass = 20,
            |e| e.highpass = 8_000,
            |e| e.lowpass = 100,
            |e| e.lowpass = 20_000,
            |e| e.drive = 100,
            |e| e.noise = 100,
            |e| e.squelch = 100,
            |e| e.reverb = 100,
            |e| e.room = 0,
            |e| e.room = 100,
            |e| e.fade = 25,
            |e| e.fade = 400,
            |e| e.volume = 0,
            |e| e.volume = 200,
            |e| (e.highpass, e.lowpass) = (299, 300),
        ];
        for (index, change) in taken.into_iter().enumerate() {
            assert!(with(change), "taken {index}");
        }
        let refused: [Change; 16] = [
            |e| e.id = NO_EFFECT,
            |e| e.id = MAX_EFFECTS + 1,
            |e| e.highpass = 19,
            |e| e.highpass = 8_001,
            |e| e.lowpass = 99,
            |e| e.lowpass = 20_001,
            |e| e.drive = 101,
            |e| e.noise = 101,
            |e| e.squelch = 101,
            |e| e.reverb = 101,
            |e| e.room = 101,
            |e| e.fade = 24,
            |e| e.fade = 401,
            |e| e.volume = 201,
            |e| (e.highpass, e.lowpass) = (300, 300),
            |e| (e.highpass, e.lowpass) = (3_000, 300),
        ];
        for (index, change) in refused.into_iter().enumerate() {
            assert!(!with(change), "refused {index}");
        }
    }

    #[test]
    fn the_table_travels_whole_and_unknown_fields_are_refused() {
        let table = VoiceEffects {
            effects: vec![VoiceEffect::neutral(1), VoiceEffect::neutral(MAX_EFFECTS)],
        };
        let mut value = serde_json::to_value(&table).unwrap();
        assert_eq!(
            serde_json::from_value::<VoiceEffects>(value.clone()).unwrap(),
            table
        );
        value["effects"][0]["wobble"] = 1.into();
        assert!(serde_json::from_value::<VoiceEffects>(value).is_err());
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A clip a ped plays, as the wire carries it: one body for the clips a script asked for and the
//! clips a game reports its engine chose.
//!
//! A clip is named by the 32-bit hashes the game's natives take: its dictionary's (the hash of the
//! `.zcd` file's stem) and its own. Its phase is how far through it is (0 to 1, as 0 to
//! [`PHASE_END`]); its rate how fast it plays (in hundredths: 100 is the clip's own speed).
//! [`phase_after`] works out where a clip is after some time, for a game that starts showing it
//! late.

use serde::{Deserialize, Serialize};

/// The whole clip, in [`Clip::phase`]'s units: phase 1.
pub const PHASE_END: u16 = u16::MAX;
/// [`Clip::rate`]'s units in one: the clip's own speed is 100.
pub const RATE_UNIT: f32 = 100.0;
/// The fastest a clip plays, either way, in [`Clip::rate`]'s units: ten times its own speed.
pub const MAX_RATE: i16 = 1000;

/// How long a script's clip takes to blend in and out when the script does not say, in
/// milliseconds: 0.125 s, what the game's own scripts give most often (blend in 5 and blend out 6
/// of the 10 calls of the animation native whose blends were read).
pub const DEFAULT_BLEND_MS: u16 = 125;
/// The longest blend in or out a script may give, in milliseconds: the longest the game's own
/// scripts give is one second, so ten covers every use.
pub const MAX_BLEND_MS: u16 = 10_000;
/// Milliseconds in a second: the game's blends are seconds.
const MS_PER_SECOND: f32 = 1000.0;

/// [`DEFAULT_BLEND_MS`], for a field an order may leave out.
pub fn default_blend_ms() -> u16 {
    DEFAULT_BLEND_MS
}

/// A blend of `ms` milliseconds (at most [`MAX_BLEND_MS`]) in seconds, as the game takes it.
pub fn blend_seconds(ms: u16) -> f32 {
    f32::from(ms.min(MAX_BLEND_MS)) / MS_PER_SECOND
}

/// Where a clip came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClipSource {
    /// A resource's script asked for it (`player:PlayAnimation`).
    Script,
    /// The game's engine chose it, and the ped's own game reported it.
    Observed,
}

/// A clip a ped plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    /// The dictionary's 32-bit hash.
    pub dictionary: u32,
    /// The clip's 32-bit hash.
    pub clip: u32,
    /// How far through it starts: 0 to [`PHASE_END`].
    pub phase: u16,
    /// How fast it plays, in hundredths of its own speed.
    pub rate: i16,
    /// The game's own animation flags (`eAnimFlags`), as they were given.
    pub flags: u32,
    pub source: ClipSource,
}

impl Clip {
    /// A script's clip, from its start at its own speed.
    pub fn script(dictionary: u32, clip: u32, flags: u32) -> Self {
        Self {
            dictionary,
            clip,
            phase: 0,
            rate: RATE_UNIT as i16,
            flags,
            source: ClipSource::Script,
        }
    }

    /// The phase as a fraction, 0 to 1.
    pub fn phase_fraction(&self) -> f32 {
        f32::from(self.phase) / f32::from(PHASE_END)
    }

    /// The rate as a multiple of the clip's own speed.
    pub fn rate_multiple(&self) -> f32 {
        f32::from(self.rate.clamp(-MAX_RATE, MAX_RATE)) / RATE_UNIT
    }

    /// Whether every value is one a game may act on: a dictionary and a clip, a rate that moves.
    pub fn valid(&self) -> bool {
        self.dictionary != 0 && self.clip != 0 && self.rate != 0 && self.rate.abs() <= MAX_RATE
    }
}

/// A phase fraction (clamped to 0..1) in [`Clip::phase`]'s units.
pub fn phase_units(fraction: f32) -> u16 {
    if fraction.is_nan() {
        return 0;
    }
    (fraction.clamp(0.0, 1.0) * f32::from(PHASE_END)).round() as u16
}

/// A rate multiple in [`Clip::rate`]'s units, within [`MAX_RATE`].
pub fn rate_units(multiple: f32) -> i16 {
    if !multiple.is_finite() {
        return RATE_UNIT as i16;
    }
    let limit = f32::from(MAX_RATE);
    (multiple * RATE_UNIT).round().clamp(-limit, limit) as i16
}

/// Where a clip that started at `start` (a fraction) is after `elapsed_ms`, played at `rate`
/// (a multiple) when the whole clip lasts `length_ms`: a fraction, wrapped when it loops; none
/// when a clip that does not loop has played out (a game that starts showing it now shows
/// nothing).
pub fn phase_after(
    start: f32,
    elapsed_ms: u64,
    rate: f32,
    length_ms: u32,
    looping: bool,
) -> Option<f32> {
    if length_ms == 0 || !start.is_finite() || !rate.is_finite() {
        return None;
    }
    let moved = elapsed_ms as f64 * f64::from(rate) / f64::from(length_ms);
    let at = f64::from(start.clamp(0.0, 1.0)) + moved;
    if looping {
        return Some(at.rem_euclid(1.0) as f32);
    }
    (0.0..=1.0).contains(&at).then_some(at as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_and_rate_travel_as_whole_numbers() {
        assert_eq!(phase_units(0.0), 0);
        assert_eq!(phase_units(1.0), PHASE_END);
        assert_eq!(phase_units(2.0), PHASE_END);
        assert_eq!(phase_units(f32::NAN), 0);
        assert_eq!(phase_units(0.5), 32768);
        assert_eq!(rate_units(1.0), 100);
        assert_eq!(rate_units(-0.5), -50);
        assert_eq!(rate_units(50.0), MAX_RATE);
        assert_eq!(rate_units(f32::INFINITY), 100);
        let clip = Clip {
            phase: phase_units(0.25),
            rate: rate_units(2.0),
            ..Clip::script(1, 2, 0)
        };
        assert!((clip.phase_fraction() - 0.25).abs() < 1e-4);
        assert_eq!(clip.rate_multiple(), 2.0);
        assert!(clip.valid());
        assert!(!Clip::script(0, 2, 0).valid());
        assert!(!Clip { rate: 0, ..clip }.valid());
    }

    #[test]
    fn a_late_game_starts_a_clip_where_it_is_now() {
        // A 2-second clip, 500 ms in: a quarter through; at double speed, half.
        assert_eq!(phase_after(0.0, 500, 1.0, 2000, false), Some(0.25));
        assert_eq!(phase_after(0.0, 500, 2.0, 2000, false), Some(0.5));
        assert_eq!(phase_after(0.5, 500, 1.0, 2000, false), Some(0.75));
        // Played out: nothing to show, unless it loops.
        assert_eq!(phase_after(0.0, 2500, 1.0, 2000, false), None);
        assert_eq!(phase_after(0.0, 2500, 1.0, 2000, true), Some(0.25));
        assert_eq!(phase_after(0.0, 6000, 1.0, 2000, true), Some(0.0));
        // Backwards, looping, wraps from the end.
        assert_eq!(phase_after(0.0, 500, -1.0, 2000, true), Some(0.75));
        // No length: nothing to work it out from.
        assert_eq!(phase_after(0.0, 500, 1.0, 0, true), None);
        assert_eq!(phase_after(f32::NAN, 500, 1.0, 2000, true), None);
    }

    #[test]
    fn a_blend_goes_to_the_game_in_seconds_and_no_longer_than_the_limit() {
        assert_eq!(blend_seconds(DEFAULT_BLEND_MS), 0.125);
        assert_eq!(blend_seconds(0), 0.0);
        assert_eq!(blend_seconds(250), 0.25);
        assert_eq!(blend_seconds(u16::MAX), 10.0);
    }

    #[test]
    fn a_clip_reads_back_as_it_was_written() {
        let clip = Clip::script(0xDEAD_BEEF, 0x1234_5678, 1);
        let text = serde_json::to_string(&clip).unwrap();
        assert_eq!(
            text,
            r#"{"dictionary":3735928559,"clip":305419896,"phase":0,"rate":100,"flags":1,"source":"script"}"#
        );
        assert_eq!(serde_json::from_str::<Clip>(&text).unwrap(), clip);
    }
}

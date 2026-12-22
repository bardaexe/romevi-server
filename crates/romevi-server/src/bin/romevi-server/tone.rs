// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A bot's voice, so one person can test hearing voice alone: a beep, half a second on and half
//! off (`bot --tone`), or a sound file over and over (`bot --speech`). Each 40 ms frame is
//! encoded as a game's speech and sent on the bot's voice lane.
use anyhow::{Context, bail};
use romevi_link::VoiceLane;
use romevi_session::datagram::voice;
use romevi_voice::{FRAME_MS, FRAME_SAMPLES, SAMPLE_RATE, codec::Encoder, wav};
use std::f32::consts::TAU;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The beep's pitch, in hertz.
const TONE_HZ: f32 = 440.0;
/// The beep's loudness: a share of full scale that is clear without being harsh.
const TONE_AMPLITUDE: f32 = 0.25;
/// Frames of beep, then the same number of silence: half a second each.
const FRAMES_ON: u64 = 500 / FRAME_MS as u64;
/// The largest 16-bit sample, the encoder's full scale.
const FULL_SCALE: f32 = i16::MAX as f32;

/// Frames between two rounds of a sound file: a second in which nothing is sent, so that the
/// voice stops as a player's does.
const PAUSE_FRAMES: u64 = 1_000 / FRAME_MS as u64;

/// What a bot says.
#[derive(Clone)]
pub(crate) enum Source {
    /// The beep.
    Beep,
    /// These samples, over and over with a pause between.
    Speech(Arc<[i16]>),
}

impl Source {
    /// The sound file at `path`.
    pub(crate) fn file(path: &Path) -> anyhow::Result<Self> {
        let size = std::fs::metadata(path)
            .with_context(|| format!("reading {}", path.display()))?
            .len();
        if size > wav::MAX_FILE as u64 {
            bail!("{} is larger than 16 MiB", path.display());
        }
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let samples = wav::read(&bytes).unwrap_or_default();
        if samples.is_empty() {
            bail!(
                "{} is not a mono 16-bit WAV file at 48,000 samples a second",
                path.display()
            );
        }
        Ok(Self::Speech(samples.into()))
    }

    /// Frame `number`'s samples; none while nothing is said.
    fn frame(&self, number: u64) -> Option<Vec<i16>> {
        match self {
            Self::Beep => Some(frame(number)),
            Self::Speech(samples) => {
                let frames = samples.len().div_ceil(FRAME_SAMPLES) as u64;
                let place = number % (frames + PAUSE_FRAMES);
                let said = samples.chunks(FRAME_SAMPLES).nth(place as usize)?;
                let mut frame = said.to_vec();
                frame.resize(FRAME_SAMPLES, 0);
                Some(frame)
            }
        }
    }
}

/// Frame `number`'s samples: the beep during the first half of each second, silence in the
/// second. The phase runs on across frames, so the beep has no clicks inside it.
pub(crate) fn frame(number: u64) -> Vec<i16> {
    if (number / FRAMES_ON) % 2 == 1 {
        return vec![0; FRAME_SAMPLES];
    }
    let first = number * FRAME_SAMPLES as u64;
    (0..FRAME_SAMPLES as u64)
        .map(|index| {
            // The sample's place in the beep's own cycle, so the phase stays small and exact.
            let cycle = SAMPLE_RATE as f32 / TONE_HZ;
            let phase = ((first + index) as f32 % cycle) / cycle;
            ((phase * TAU).sin() * TONE_AMPLITUDE * FULL_SCALE) as i16
        })
        .collect()
}

/// What one bot's voice needs: what it says, its lane, the encoder and how many frames went out.
pub(crate) struct Tone {
    source: Source,
    lane: VoiceLane,
    encoder: Encoder,
    sent: u64,
}

impl Tone {
    pub(crate) fn new(lane: VoiceLane, source: Source) -> anyhow::Result<Self> {
        Ok(Self {
            source,
            lane,
            encoder: Encoder::new()?,
            sent: 0,
        })
    }

    /// Sends every frame due by `elapsed` (from the bot's start). A frame that cannot go out is
    /// skipped: late speech is worth nothing.
    pub(crate) fn speak(&mut self, elapsed: Duration) {
        let due = elapsed.as_millis() as u64 / u64::from(FRAME_MS);
        while self.sent < due {
            let number = self.sent;
            self.sent += 1;
            // A datagram's sequence is never 0.
            let sequence = (number as u32).wrapping_add(1).max(1);
            let Some(samples) = self.source.frame(number) else {
                continue;
            };
            let Ok(packet) = self.encoder.encode(&samples, sequence) else {
                continue;
            };
            if let Ok(datagram) = voice::speak(packet.sequence(), packet.bytes()) {
                let _ = self.lane.send(&datagram);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beep_is_on_for_half_a_second_and_off_for_the_other() {
        let loud = |number| {
            frame(number)
                .iter()
                .any(|sample| sample.unsigned_abs() > 1000)
        };
        assert!(loud(0));
        assert!(loud(FRAMES_ON - 1));
        assert!(!loud(FRAMES_ON));
        assert!(!loud(2 * FRAMES_ON - 1));
        assert!(loud(2 * FRAMES_ON));
        assert_eq!(frame(3).len(), FRAME_SAMPLES);
        let peak = frame(0).iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(f32::from(peak) <= TONE_AMPLITUDE * FULL_SCALE + 1.0);
        // The phase runs on: the next frame starts where this one stopped.
        let (one, two) = (frame(0), frame(1));
        let step = (i32::from(two[0]) - i32::from(one[FRAME_SAMPLES - 1])).abs();
        assert!(step < 1000, "{step}");
    }

    #[test]
    fn a_file_is_said_again_and_again_with_a_pause() {
        // A frame and a half.
        let samples: Vec<i16> = vec![7; FRAME_SAMPLES * 3 / 2];
        let source = Source::Speech(samples.into());
        let round = 2 + PAUSE_FRAMES;
        for start in [0, round, 5 * round] {
            assert_eq!(source.frame(start), Some(vec![7; FRAME_SAMPLES]));
            let last = source.frame(start + 1).unwrap();
            assert_eq!(last.len(), FRAME_SAMPLES);
            assert_eq!((last[0], last[FRAME_SAMPLES - 1]), (7, 0));
            assert_eq!(source.frame(start + 2), None);
            assert_eq!(source.frame(start + round - 1), None);
        }
        assert!(Source::file(Path::new("no-such-file.wav")).is_err());
    }
}

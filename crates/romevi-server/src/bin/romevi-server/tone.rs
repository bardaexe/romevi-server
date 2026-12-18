// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `bot --tone`: a bot that "speaks" a beep, half a second on and half off, so one person can
//! test hearing voice alone. Each 40 ms frame is encoded as a game's speech and sent on the
//! bot's voice lane.
use romevi_link::VoiceLane;
use romevi_session::datagram::voice;
use romevi_voice::{FRAME_MS, FRAME_SAMPLES, SAMPLE_RATE, codec::Encoder};
use std::f32::consts::TAU;
use std::time::Duration;

/// The beep's pitch, in hertz.
const TONE_HZ: f32 = 440.0;
/// The beep's loudness: a share of full scale that is clear without being harsh.
const TONE_AMPLITUDE: f32 = 0.25;
/// Frames of beep, then the same number of silence: half a second each.
const FRAMES_ON: u64 = 500 / FRAME_MS as u64;
/// The largest 16-bit sample, the encoder's full scale.
const FULL_SCALE: f32 = i16::MAX as f32;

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

/// What one bot's beep needs: its lane, the encoder and how many frames went out.
pub(crate) struct Tone {
    lane: VoiceLane,
    encoder: Encoder,
    sent: u64,
}

impl Tone {
    pub(crate) fn new(lane: VoiceLane) -> anyhow::Result<Self> {
        Ok(Self {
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
            let Ok(packet) = self.encoder.encode(&frame(number), sequence) else {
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
}

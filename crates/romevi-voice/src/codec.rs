// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Opus for voice (48 kHz mono, one 40 ms frame a packet) and where a voice sits in the
//! listener's ears.
use opus_pure::{Application, MAX_PACKET_SAMPLES, OpusDecoder, OpusEncoder};

use crate::{FRAME_SAMPLES, MAX_PACKET, SAMPLE_RATE, VoiceError, packet::Packet};

/// A rate that keeps speech clear at a fraction of the encoder's music default.
const VOICE_BITRATE: i32 = 32_000;

/// Metres within which a voice counts as at the listener's own spot: it is heard centred, not
/// panned, because the side it is on cannot be told apart from rounding.
const CENTRED_WITHIN: f32 = 0.01;
/// The curve of a voice that fades evenly to its radius.
pub const EVEN_CURVE: f32 = 1.0;

fn codec_error(error: opus_pure::Error) -> VoiceError {
    VoiceError::Codec(error.to_string())
}

/// Turns captured frames into packets.
pub struct Encoder(OpusEncoder);

impl Encoder {
    pub fn new() -> Result<Self, VoiceError> {
        let mut encoder =
            OpusEncoder::new(SAMPLE_RATE as i32, 1, Application::Voip).map_err(codec_error)?;
        encoder.bitrate_bps = VOICE_BITRATE;
        Ok(Self(encoder))
    }

    /// Encodes exactly one frame of 16-bit samples as packet number `sequence`.
    pub fn encode(&mut self, samples: &[i16], sequence: u32) -> Result<Packet, VoiceError> {
        if samples.len() != FRAME_SAMPLES {
            return Err(VoiceError::Frame);
        }
        // The buffer's size is the packet's byte budget: one Opus frame at most.
        let mut bytes = vec![0; MAX_PACKET];
        let length = self
            .0
            .encode_s16(samples, FRAME_SAMPLES, &mut bytes)
            .map_err(codec_error)?;
        bytes.truncate(length);
        Packet::new(sequence, bytes)
    }

    /// Encodes exactly one frame of samples in −1 to 1 as packet number `sequence`.
    pub fn encode_float(&mut self, samples: &[f32], sequence: u32) -> Result<Packet, VoiceError> {
        if samples.len() != FRAME_SAMPLES {
            return Err(VoiceError::Frame);
        }
        let mut bytes = vec![0; MAX_PACKET];
        let length = self
            .0
            .encode(samples, FRAME_SAMPLES, &mut bytes)
            .map_err(codec_error)?;
        bytes.truncate(length);
        Packet::new(sequence, bytes)
    }
}

/// Turns one speaker's packets back into frames. Opus decoders keep state between packets, so
/// each speaker needs its own.
pub struct Decoder(OpusDecoder);

impl Decoder {
    pub fn new() -> Result<Self, VoiceError> {
        OpusDecoder::new(SAMPLE_RATE as i32, 1)
            .map(Self)
            .map_err(codec_error)
    }

    /// Decodes a packet into exactly one frame of samples in −1 to 1.
    pub fn decode(&mut self, packet: &Packet) -> Result<Vec<f32>, VoiceError> {
        self.frame(packet.bytes(), MAX_PACKET_SAMPLES)
    }

    /// One frame in place of a packet that was lost: the codec's own guess from what came
    /// before (given no data, it conceals the loss).
    pub fn conceal(&mut self) -> Result<Vec<f32>, VoiceError> {
        self.frame(&[], FRAME_SAMPLES)
    }

    /// Forgets what came before: the next packet starts afresh.
    pub fn reset(&mut self) -> Result<(), VoiceError> {
        self.0.reset_state().map_err(codec_error)
    }

    fn frame(&mut self, bytes: &[u8], room: usize) -> Result<Vec<f32>, VoiceError> {
        let mut samples = vec![0.0; room];
        let decoded = self
            .0
            .decode(bytes, room, &mut samples)
            .map_err(codec_error)?;
        if decoded != FRAME_SAMPLES {
            return Err(VoiceError::Frame);
        }
        samples.truncate(FRAME_SAMPLES);
        Ok(samples)
    }
}

/// The left and right gains of a voice at `speaker` for a listener at `listener` (position and
/// the way it faces in the horizontal plane, unit length, or `[0, 0]` when unknown), fading to
/// silence at `radius` metres and panned by which side of the listener it is on, at constant
/// power (left² + right² = volume²).
pub fn gains(listener: ([f32; 3], [f32; 2]), speaker: [f32; 3], radius: f32) -> [f32; 2] {
    gains_curved(listener, speaker, radius, EVEN_CURVE)
}

/// [`gains`] with the fade over distance raised to `curve`: below 1 the voice stays loud longer
/// and drops near the radius, above 1 it drops early. It is silent at the radius either way.
pub fn gains_curved(
    listener: ([f32; 3], [f32; 2]),
    speaker: [f32; 3],
    radius: f32,
    curve: f32,
) -> [f32; 2] {
    let (position, facing) = listener;
    let finite = position
        .iter()
        .chain(&speaker)
        .chain(&facing)
        .chain([&radius, &curve])
        .all(|v| v.is_finite());
    if !finite || radius <= 0.0 || curve <= 0.0 {
        return [0.0; 2];
    }
    let offset = [
        speaker[0] - position[0],
        speaker[1] - position[1],
        speaker[2] - position[2],
    ];
    let distance = offset.iter().map(|v| v * v).sum::<f32>().sqrt();
    let even = (1.0 - distance / radius).clamp(0.0, 1.0);
    let volume = if curve == EVEN_CURVE {
        even
    } else {
        even.powf(curve)
    };
    // The listener's right hand, in the horizontal plane: facing north (+y), east (+x).
    let right = [facing[1], -facing[0]];
    let side = if distance <= CENTRED_WITHIN {
        0.0
    } else {
        ((offset[0] * right[0] + offset[1] * right[1]) / distance).clamp(-1.0, 1.0)
    };
    [
        volume * ((1.0 - side) / 2.0).sqrt(),
        volume * ((1.0 + side) / 2.0).sqrt(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_goes_through_the_codec() {
        let mut encoder = Encoder::new().unwrap();
        let mut decoder = Decoder::new().unwrap();
        let packet = encoder.encode(&[0; FRAME_SAMPLES], 9).unwrap();
        assert!(packet.bytes().len() <= MAX_PACKET);
        assert_eq!(packet.sequence(), 9);
        let samples = decoder.decode(&packet).unwrap();
        assert_eq!(samples.len(), FRAME_SAMPLES);
        assert!(samples.iter().all(|s| s.abs() <= 0.01));

        assert!(matches!(
            encoder.encode(&[0; FRAME_SAMPLES - 1], 1),
            Err(VoiceError::Frame)
        ));
        assert!(matches!(
            encoder.encode(&[0; FRAME_SAMPLES + 1], 1),
            Err(VoiceError::Frame)
        ));
    }

    #[test]
    fn a_tone_keeps_its_length() {
        let mut encoder = Encoder::new().unwrap();
        let mut decoder = Decoder::new().unwrap();
        for sequence in 0..5 {
            let tone: Vec<i16> = (0..FRAME_SAMPLES)
                .map(|i| ((i as f32 * 0.05).sin() * 8000.0) as i16)
                .collect();
            let packet = encoder.encode(&tone, sequence).unwrap();
            assert!(packet.bytes().len() <= MAX_PACKET);
            assert_eq!(decoder.decode(&packet).unwrap().len(), FRAME_SAMPLES);
        }
    }

    #[test]
    fn concealment_and_floats_keep_the_frame() {
        let mut encoder = Encoder::new().unwrap();
        let mut decoder = Decoder::new().unwrap();
        let tone: Vec<f32> = (0..FRAME_SAMPLES)
            .map(|i| (i as f32 * 0.05).sin() * 0.25)
            .collect();
        let packet = encoder.encode_float(&tone, 1).unwrap();
        assert!(packet.bytes().len() <= MAX_PACKET);
        assert_eq!(decoder.decode(&packet).unwrap().len(), FRAME_SAMPLES);
        assert_eq!(decoder.conceal().unwrap().len(), FRAME_SAMPLES);
        decoder.reset().unwrap();
        assert_eq!(decoder.decode(&packet).unwrap().len(), FRAME_SAMPLES);
        assert!(matches!(
            encoder.encode_float(&tone[1..], 2),
            Err(VoiceError::Frame)
        ));
    }

    /// Facing north (+y).
    const NORTH: [f32; 2] = [0.0, 1.0];

    #[test]
    fn voices_fade_and_pan() {
        let at = ([0.0, 0.0, 0.0], NORTH);
        assert_eq!(gains(at, [30.0, 0.0, 0.0], 30.0), [0.0, 0.0]);
        assert_eq!(gains(at, [0.0, 0.0, 45.0], 30.0), [0.0, 0.0]);

        // Facing north, a voice to the east is on the right, to the west on the left.
        let [left, right] = gains(at, [10.0, 0.0, 0.0], 30.0);
        assert!(right > left, "{left} {right}");
        let [left, right] = gains(at, [-10.0, 0.0, 0.0], 30.0);
        assert!(left > right, "{left} {right}");
        // Ahead and behind: in the middle.
        let [left, right] = gains(at, [0.0, 10.0, 0.0], 30.0);
        assert!((left - right).abs() < 1e-6);

        // The four ways to face, a voice to the east: on the right facing north, ahead facing
        // east, on the left facing south, behind facing west.
        let east = [10.0, 0.0, 0.0];
        let side = |facing: [f32; 2]| {
            let [left, right] = gains(([0.0; 3], facing), east, 30.0);
            right - left
        };
        assert!(side(NORTH) > 0.1);
        assert!(side([1.0, 0.0]).abs() < 1e-6);
        assert!(side([0.0, -1.0]) < -0.1);
        assert!(side([-1.0, 0.0]).abs() < 1e-6);
        // Unknown facing: in the middle.
        assert!(side([0.0, 0.0]).abs() < 1e-6);

        for speaker in [[3.0, 4.0, 0.0], [-7.0, 2.0, 5.0], [0.0, -20.0, 1.0]] {
            let [left, right] = gains(at, speaker, 30.0);
            let distance = speaker.iter().map(|v| v * v).sum::<f32>().sqrt();
            let volume = 1.0 - distance / 30.0;
            assert!((left * left + right * right - volume * volume).abs() < 1e-5);
        }

        assert_eq!(gains(at, [f32::NAN, 0.0, 0.0], 30.0), [0.0, 0.0]);
        assert_eq!(
            gains(([f32::INFINITY, 0.0, 0.0], NORTH), [0.0; 3], 30.0),
            [0.0, 0.0]
        );
        assert_eq!(
            gains(([0.0; 3], [f32::NAN, 0.0]), [1.0, 0.0, 0.0], 30.0),
            [0.0, 0.0]
        );
        assert_eq!(gains(at, [1.0, 0.0, 0.0], 0.0), [0.0, 0.0]);
        assert_eq!(gains(at, [1.0, 0.0, 0.0], f32::NAN), [0.0, 0.0]);

        let [left, right] = gains(at, [0.0; 3], 30.0);
        assert_eq!(left, right);
        assert!((left * left + right * right - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_curve_bends_the_fade_and_keeps_its_ends() {
        let at = ([0.0; 3], NORTH);
        let loudness = |distance: f32, curve: f32| {
            let [left, right] = gains_curved(at, [distance, 0.0, 0.0], 30.0, curve);
            (left * left + right * right).sqrt()
        };
        for distance in [0.0, 7.0, 15.0, 29.0] {
            assert_eq!(
                gains_curved(at, [0.0, distance, 0.0], 30.0, EVEN_CURVE),
                gains(at, [0.0, distance, 0.0], 30.0)
            );
        }
        assert!((loudness(15.0, 0.5) - 0.5f32.sqrt()).abs() < 1e-5);
        assert!((loudness(15.0, 2.0) - 0.25).abs() < 1e-5);
        for curve in [0.25, 0.5, 1.0, 2.0, 4.0] {
            assert!((loudness(0.0, curve) - 1.0).abs() < 1e-5);
            assert_eq!(loudness(30.0, curve), 0.0);
        }
        for bad in [0.0, -1.0, f32::NAN] {
            assert_eq!(gains_curved(at, [1.0, 0.0, 0.0], 30.0, bad), [0.0; 2]);
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One 40 ms mono Opus frame per network packet.
use crate::{FRAME_SAMPLES, MAX_PACKET, VoiceError, packet::Packet};
use opus_pure::{Application, OpusDecoder, OpusEncoder};

pub struct Encoder(OpusEncoder);
pub struct Decoder(OpusDecoder);

impl Encoder {
    pub fn new() -> Result<Self, VoiceError> {
        OpusEncoder::new(48000, 1, Application::Voip)
            .map(Self)
            .map_err(|e| VoiceError::Codec(e.to_string()))
    }
    pub fn encode(&mut self, sequence: u32, samples: &[i16]) -> Result<Packet, VoiceError> {
        if samples.len() != FRAME_SAMPLES {
            return Err(VoiceError::Frame);
        }
        let mut bytes = vec![0u8; MAX_PACKET];
        let length = self
            .0
            .encode_s16(samples, FRAME_SAMPLES, &mut bytes)
            .map_err(|e| VoiceError::Codec(e.to_string()))?;
        bytes.truncate(length);
        Packet::new(sequence, bytes)
    }
}

impl Decoder {
    pub fn new() -> Result<Self, VoiceError> {
        OpusDecoder::new(48000, 1)
            .map(Self)
            .map_err(|e| VoiceError::Codec(e.to_string()))
    }
    pub fn decode(&mut self, packet: &Packet) -> Result<Vec<f32>, VoiceError> {
        let mut samples = vec![0.0; FRAME_SAMPLES];
        let length = self
            .0
            .decode(packet.bytes(), FRAME_SAMPLES, &mut samples)
            .map_err(|e| VoiceError::Codec(e.to_string()))?;
        if length != FRAME_SAMPLES {
            return Err(VoiceError::Frame);
        }
        Ok(samples)
    }
}

/// Distance falloff and constant-power left/right positioning, zero outside range.
pub fn gains(listener: ([f32; 3], f32), speaker: [f32; 3], radius: f32) -> [f32; 2] {
    if radius <= 0.0
        || !radius.is_finite()
        || !listener.1.is_finite()
        || !listener.0.iter().chain(&speaker).all(|v| v.is_finite())
    {
        return [0.0; 2];
    }
    let delta = [
        speaker[0] - listener.0[0],
        speaker[1] - listener.0[1],
        speaker[2] - listener.0[2],
    ];
    let distance = delta.iter().map(|x| x * x).sum::<f32>().sqrt();
    let volume = (1.0 - distance / radius).clamp(0.0, 1.0);
    let side = if distance > 0.01 {
        (delta[0] * (-listener.1.sin()) + delta[1] * listener.1.cos()) / distance
    } else {
        0.0
    };
    [
        volume * ((1.0 - side.clamp(-1.0, 1.0)) * 0.5).sqrt(),
        volume * ((1.0 + side.clamp(-1.0, 1.0)) * 0.5).sqrt(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn silence_roundtrips_with_correct_duration() {
        let packet = Encoder::new()
            .unwrap()
            .encode(4, &[0; FRAME_SAMPLES])
            .unwrap();
        let decoded = Decoder::new().unwrap().decode(&packet).unwrap();
        assert_eq!(decoded.len(), FRAME_SAMPLES);
        assert!(decoded.iter().all(|v| v.abs() < 0.01));
    }
    #[test]
    fn spatial_audio_fades_and_pans() {
        assert_eq!(gains(([0.0; 3], 0.0), [30.0, 0.0, 0.0], 30.0), [0.0; 2]);
        let right = gains(([0.0; 3], 0.0), [0.0, 10.0, 0.0], 30.0);
        assert!(right[1] > right[0]);
        let left = gains(([0.0; 3], 0.0), [0.0, -10.0, 0.0], 30.0);
        assert!(left[0] > left[1]);
    }
}

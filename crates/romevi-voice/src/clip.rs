// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Voice clips: a recording of the microphone as an Ogg Opus file (RFC 7845), written as the
//! frames come ([`ClipWriter`]) and read back packet by packet ([`ClipReader`]).
//!
//! The writer hands out whole Ogg pages only, about one a second: whatever was handed out so far
//! is a file a player can play. A clip is mono at 48 kHz in 40 ms frames, encoded as voice is.

use std::io::Read;

use opus_pure::{Application, OggOpusReader, OggOpusWriter, OpusEncoder, OpusHead};

use crate::{FRAME_SAMPLES, MAX_PACKET, SAMPLE_RATE, VoiceError};

/// The clip's bitrate: the voice's own.
const CLIP_BITRATE: i32 = 32_000;
/// The bytes of Opus gathered before a page is handed out: about a second of speech.
const PAGE_BYTES: usize = 4096;

fn codec_error(error: opus_pure::Error) -> VoiceError {
    VoiceError::Codec(error.to_string())
}

/// A clip being written.
pub struct ClipWriter {
    encoder: OpusEncoder,
    ogg: OggOpusWriter<Vec<u8>>,
    /// The frames written.
    frames: u64,
}

impl ClipWriter {
    /// A new clip; its first pages (the Opus head and tags) are ready at once ([`Self::take`]).
    pub fn new() -> Result<Self, VoiceError> {
        let mut encoder =
            OpusEncoder::new(SAMPLE_RATE as i32, 1, Application::Voip).map_err(codec_error)?;
        encoder.bitrate_bps = CLIP_BITRATE;
        let head = OpusHead::for_encoder(&encoder, SAMPLE_RATE);
        let mut ogg = OggOpusWriter::new(Vec::new(), head).map_err(codec_error)?;
        ogg.set_page_target(PAGE_BYTES);
        Ok(Self {
            encoder,
            ogg,
            frames: 0,
        })
    }

    /// Encode one frame of `FRAME_SAMPLES` samples in −1 to 1.
    pub fn frame(&mut self, samples: &[f32]) -> Result<(), VoiceError> {
        if samples.len() != FRAME_SAMPLES {
            return Err(VoiceError::Frame);
        }
        let mut bytes = vec![0; MAX_PACKET];
        let length = self
            .encoder
            .encode(samples, FRAME_SAMPLES, &mut bytes)
            .map_err(codec_error)?;
        bytes.truncate(length);
        self.ogg.write_packet(&bytes).map_err(codec_error)?;
        self.frames += 1;
        Ok(())
    }

    /// The whole pages written since the last call (none until a page fills).
    pub fn take(&mut self) -> Vec<u8> {
        self.ogg.get_mut().map(std::mem::take).unwrap_or_default()
    }

    /// How many frames were written.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The clip ends: its last pages, the final one marked as the end.
    pub fn finish(self) -> Result<Vec<u8>, VoiceError> {
        self.ogg.finish().map_err(codec_error)
    }
}

/// A clip being read: its Opus packets, one 40 ms frame each.
pub struct ClipReader<R: Read> {
    ogg: OggOpusReader<R>,
}

impl<R: Read> ClipReader<R> {
    /// Reads a clip from `source`; anything but a mono clip is refused.
    pub fn new(source: R) -> Result<Self, VoiceError> {
        let ogg = OggOpusReader::new(source).map_err(codec_error)?;
        if ogg.head().channel_count != 1 {
            return Err(VoiceError::Frame);
        }
        Ok(Self { ogg })
    }

    /// The next packet: none at the end. One that is not a 40 ms frame of at most
    /// [`MAX_PACKET`] bytes (what games play) is refused.
    pub fn next_packet(&mut self) -> Result<Option<Vec<u8>>, VoiceError> {
        let Some(packet) = self.ogg.read_packet().map_err(codec_error)? else {
            return Ok(None);
        };
        let samples = opus_pure::packet::samples_48k(&packet.data).map_err(codec_error)?;
        if packet.data.len() > MAX_PACKET || samples != FRAME_SAMPLES {
            return Err(VoiceError::Frame);
        }
        Ok(Some(packet.data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Decoder;
    use crate::packet::Packet;

    /// A tone, so the encoder has something to say.
    fn tone(frame: u64) -> Vec<f32> {
        (0..FRAME_SAMPLES)
            .map(|n| ((frame as f32 * FRAME_SAMPLES as f32 + n as f32) * 0.05).sin() * 0.3)
            .collect()
    }

    #[test]
    fn a_clip_is_written_in_whole_pages_and_reads_back_frame_by_frame() {
        let mut writer = ClipWriter::new().unwrap();
        let mut file = writer.take();
        assert!(
            romevi_session::record::ogg_pages(&file),
            "the head comes first"
        );
        let frames = 60;
        for frame in 0..frames {
            writer.frame(&tone(frame)).unwrap();
            let pages = writer.take();
            if !pages.is_empty() {
                assert!(romevi_session::record::ogg_pages(&pages));
            }
            file.extend_from_slice(&pages);
        }
        assert_eq!(writer.frames(), frames);
        let last = writer.finish().unwrap();
        assert!(romevi_session::record::ogg_pages(&last));
        file.extend_from_slice(&last);
        let mut reader = ClipReader::new(file.as_slice()).unwrap();
        let mut decoder = Decoder::new().unwrap();
        let mut samples = 0;
        while let Some(packet) = reader.next_packet().unwrap() {
            let packet = Packet::new(1, packet).unwrap();
            samples += decoder.decode(&packet).unwrap().len();
        }
        assert_eq!(samples, frames as usize * FRAME_SAMPLES);
    }

    #[test]
    fn a_frame_of_another_size_and_a_file_that_is_no_clip_are_refused() {
        let mut writer = ClipWriter::new().unwrap();
        assert!(writer.frame(&[0.0; 10]).is_err());
        assert!(ClipReader::new(&b"not a clip"[..]).is_err());
    }
}

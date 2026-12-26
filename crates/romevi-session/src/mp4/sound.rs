// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A recording's sound track: AAC (`mp4a` by ISO/IEC 14496-14, its `esds` by ISO/IEC 14496-1,
//! 7.2.6), 1024 samples a unit.

use super::movie::{ONE_8_8, mdia, tkhd};
use super::{Body, SOUND, full, plain};
use crate::screen::{SOUND_BYTES_PER_SECOND, SOUND_CHANNELS, SOUND_RATE, SOUND_UNIT, TIMESCALE};

/// What an AAC decoder needs to know beforehand (`AudioSpecificConfig`, ISO/IEC 14496-3, 1.6.2.1):
/// the encoder says it.
pub type AacConfig = [u8; 2];
/// AAC LC at 48 kHz in stereo: the one a recording holds.
pub const AAC_LC_48000_STEREO: AacConfig = [0x11, 0x90];

/// The bits a sample had before it was encoded, as an audio sample entry says them.
const SAMPLE_BITS: u16 = 16;
/// The descriptors of an `esds`, by their tags.
const ES_DESCRIPTOR: u8 = 0x03;
const DECODER_CONFIG: u8 = 0x04;
const DECODER_SPECIFIC_INFO: u8 = 0x05;
const SYNC_LAYER_CONFIG: u8 = 0x06;
/// The object type of MPEG-4 audio, and the stream type of sound (six bits, then "not upstream" and
/// a bit that is always 1).
const MPEG4_AUDIO: u8 = 0x40;
const AUDIO_STREAM: u8 = (0x05 << 2) | 1;
/// The sync layer as MP4 files have it.
const SYNC_LAYER_OF_MP4: u8 = 0x02;
/// The handler's name, ended by a zero.
const HANDLER_NAME: &[u8] = b"Sound\0";

/// The sound's `ticks` (samples of [`SOUND_RATE`]) as the picture counts them ([`TIMESCALE`]). None
/// when they are more than the picture could count.
pub(super) fn in_picture_ticks(ticks: u64) -> Option<u64> {
    Some(ticks.checked_mul(u64::from(TIMESCALE))? / u64::from(SOUND_RATE))
}

/// The ticks `units` units last.
pub(super) fn ticks(units: usize) -> u64 {
    units as u64 * u64::from(SOUND_UNIT)
}

/// The track of the sound `config` describes.
pub(super) fn trak(config: AacConfig) -> Vec<u8> {
    let head = full(*b"smhd", 0, 0, &[0; 4]);
    let media = mdia(SOUND_RATE, *b"soun", HANDLER_NAME, &head, &entry(config));
    plain(*b"trak", &[tkhd(SOUND, ONE_8_8, (0, 0)), media].concat())
}

/// The sample entry: `mp4a`.
fn entry(config: AacConfig) -> Vec<u8> {
    let body = Body::default()
        .zeros(6)
        .u16(1) // data reference
        .zeros(8)
        .u16(SOUND_CHANNELS)
        .u16(SAMPLE_BITS)
        .zeros(4)
        .u32(SOUND_RATE << 16)
        .bytes(&full(*b"esds", 0, 0, &descriptors(config)));
    plain(*b"mp4a", &body.0)
}

/// The descriptors in an `esds`, one inside another.
fn descriptors(config: AacConfig) -> Vec<u8> {
    let bits_a_second = SOUND_BYTES_PER_SECOND * 8;
    let decoder = Body::default()
        .bytes(&[MPEG4_AUDIO, AUDIO_STREAM])
        .zeros(3) // the decoder's buffer: not said
        .u32(bits_a_second)
        .u32(bits_a_second)
        .bytes(&descriptor(DECODER_SPECIFIC_INFO, &config));
    let stream = Body::default()
        .u16(0) // the stream's number: none in a file
        .bytes(&[0])
        .bytes(&descriptor(DECODER_CONFIG, &decoder.0))
        .bytes(&descriptor(SYNC_LAYER_CONFIG, &[SYNC_LAYER_OF_MP4]));
    descriptor(ES_DESCRIPTOR, &stream.0)
}

/// A descriptor: its tag, its length (one byte holds up to 127) and its body.
fn descriptor(tag: u8, body: &[u8]) -> Vec<u8> {
    debug_assert!(body.len() < 0x80);
    let mut bytes = vec![tag, body.len() as u8];
    bytes.extend_from_slice(body);
    bytes
}

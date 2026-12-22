// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sound files for the tools that test voice without a microphone or a game: mono 16-bit WAV
//! files at voice's own rate, read and written.
use crate::{SAMPLE_RATE, VoiceError};

/// The largest file read, in bytes: about three minutes of sound.
pub const MAX_FILE: usize = 16 * 1024 * 1024;

/// The bytes of the file's own header: `RIFF`, a length and `WAVE`.
const FILE_HEADER: usize = 12;
/// The bytes of a chunk's header: its name and its length.
const CHUNK_HEADER: usize = 8;
/// The bytes of the format chunk of plain samples.
const FORMAT_LENGTH: u32 = 16;
/// The format number of plain samples.
const PCM: u16 = 1;
const BITS: u16 = 16;
const BYTES_PER_SAMPLE: u16 = BITS / 8;

/// The format chunk of the only files taken: plain samples, mono, 16 bits, at [`SAMPLE_RATE`].
fn format() -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(PCM.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(SAMPLE_RATE.to_le_bytes());
    bytes.extend((SAMPLE_RATE * u32::from(BYTES_PER_SAMPLE)).to_le_bytes());
    bytes.extend(BYTES_PER_SAMPLE.to_le_bytes());
    bytes.extend(BITS.to_le_bytes());
    bytes
}

/// The samples of the WAV file `bytes`; refused unless it is mono, 16-bit and 48,000 samples a
/// second.
pub fn read(bytes: &[u8]) -> Result<Vec<i16>, VoiceError> {
    if bytes.len() > MAX_FILE || !bytes.starts_with(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(VoiceError::Frame);
    }
    let mut rest = bytes.get(FILE_HEADER..).ok_or(VoiceError::Frame)?;
    let mut known = false;
    loop {
        let (header, after) = rest
            .split_at_checked(CHUNK_HEADER)
            .ok_or(VoiceError::Frame)?;
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let body = after.get(..length).ok_or(VoiceError::Frame)?;
        match &header[..4] {
            b"fmt " => known = body.starts_with(&format()),
            b"data" if known => {
                let samples = body.as_chunks::<2>().0.iter();
                return Ok(samples.map(|sample| i16::from_le_bytes(*sample)).collect());
            }
            b"data" => return Err(VoiceError::Frame),
            _ => {}
        }
        // A chunk of an odd length is followed by one byte of padding.
        rest = after.get(length + length % 2..).ok_or(VoiceError::Frame)?;
    }
}

/// `samples` as a WAV file.
pub fn write(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() * usize::from(BYTES_PER_SAMPLE);
    let after_length = FILE_HEADER - CHUNK_HEADER + 2 * CHUNK_HEADER + FORMAT_LENGTH as usize;
    let mut bytes = Vec::with_capacity(CHUNK_HEADER + after_length + data);
    bytes.extend(b"RIFF");
    bytes.extend(((after_length + data) as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(FORMAT_LENGTH.to_le_bytes());
    bytes.extend(format());
    bytes.extend(b"data");
    bytes.extend((data as u32).to_le_bytes());
    bytes.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_comes_back_as_it_was_written() {
        let samples = [0, 1, -1, i16::MAX, i16::MIN];
        let file = write(&samples);
        assert_eq!(file.len(), 44 + 10);
        assert_eq!(file[4..8], (file.len() as u32 - 8).to_le_bytes());
        assert_eq!(read(&file).unwrap(), samples);
        // A chunk of notes before the samples, its odd length padded.
        let mut noted = file[..36].to_vec();
        noted.extend(b"LIST\x03\0\0\0abc\0");
        noted.extend(&file[36..]);
        assert_eq!(read(&noted).unwrap(), samples);
    }

    #[test]
    fn other_files_and_cut_ones_are_refused() {
        let file = write(&[1, 2, 3]);
        for end in 0..file.len() {
            assert!(read(&file[..end]).is_err(), "{end}");
        }
        // Stereo, another rate, 8 bits, no samples' format.
        for (at, value) in [(22, 2), (24, 0x44), (34, 8), (20, 3)] {
            let mut other = file.clone();
            other[at] = value;
            assert!(read(&other).is_err(), "{at}");
        }
        let mut huge = file;
        huge[40..44].fill(0xFF);
        assert!(read(&huge).is_err());
    }
}

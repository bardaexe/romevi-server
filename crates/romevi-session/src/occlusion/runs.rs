// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The occlusion map's small codecs: run-length coding of fixed-width words, the CRC-32 of a
//! tile, and a reader that refuses to read past the end.
use super::OcclusionError;

/// The longest run one pair holds.
const MAX_RUN: usize = u16::MAX as usize;
/// The CRC-32 polynomial (IEEE 802.3, reflected).
const CRC_POLYNOMIAL: u32 = 0xEDB8_8320;

/// `words` (each `width` bytes, little-endian) as runs: a u16 count, then the word.
pub(super) fn encode(words: &[u64], width: usize, out: &mut Vec<u8>) {
    let mut index = 0;
    while index < words.len() {
        let word = words[index];
        let run = words[index..]
            .iter()
            .take(MAX_RUN)
            .take_while(|other| **other == word)
            .count();
        out.extend_from_slice(&(run as u16).to_le_bytes());
        out.extend_from_slice(&word.to_le_bytes()[..width]);
        index += run;
    }
}

/// `count` words of `width` bytes read back from runs; refused unless the runs add up to it.
pub(super) fn decode(
    reader: &mut Reader,
    width: usize,
    count: usize,
) -> Result<Vec<u64>, OcclusionError> {
    let mut words = Vec::with_capacity(count);
    while words.len() < count {
        let run = usize::from(reader.u16()?);
        let mut bytes = [0u8; 8];
        bytes[..width].copy_from_slice(reader.take(width)?);
        if run == 0 || words.len() + run > count {
            return Err(OcclusionError::Size);
        }
        words.extend(std::iter::repeat_n(u64::from_le_bytes(bytes), run));
    }
    Ok(words)
}

/// The CRC-32 of `bytes`.
pub(super) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..u8::BITS {
            let low = crc & 1;
            crc >>= 1;
            if low != 0 {
                crc ^= CRC_POLYNOMIAL;
            }
        }
    }
    !crc
}

/// Bytes read in order; reading past the end is [`OcclusionError::Truncated`].
pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub(super) fn take(&mut self, count: usize) -> Result<&'a [u8], OcclusionError> {
        let end = self
            .at
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(OcclusionError::Truncated)?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    pub(super) fn u16(&mut self) -> Result<u16, OcclusionError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub(super) fn i16(&mut self) -> Result<i16, OcclusionError> {
        Ok(i16::from_le_bytes(self.array()?))
    }

    pub(super) fn u32(&mut self) -> Result<u32, OcclusionError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub(super) fn f32(&mut self) -> Result<f32, OcclusionError> {
        Ok(f32::from_le_bytes(self.array()?))
    }

    pub(super) fn array<const N: usize>(&mut self) -> Result<[u8; N], OcclusionError> {
        let mut array = [0u8; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    /// Whether every byte was read.
    pub(super) fn done(&self) -> bool {
        self.at == self.bytes.len()
    }
}

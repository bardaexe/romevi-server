// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`Bits`, `u16_at`, `u32_at`). Changed by the ROME VI
// contributors, 2026: names written out, a file of its own.

//! Reading a movie's bytes: little-endian numbers at a place, and the bit fields of a shape
//! (most significant bit first, as the movie format packs them).

/// A run of bit fields, read from the start of `bytes`.
pub(super) struct Bits<'a> {
    bytes: &'a [u8],
    /// The next bit, from the first byte's highest.
    at: usize,
}

/// The bits of a byte.
const BYTE: usize = 8;
/// The highest bit's place in a byte.
const HIGHEST: usize = 7;

impl<'a> Bits<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The next `count` bits as an unsigned number; none past the end.
    pub(super) fn unsigned(&mut self, count: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let byte = *self.bytes.get(self.at / BYTE)?;
            value = (value << 1) | u32::from((byte >> (HIGHEST - self.at % BYTE)) & 1);
            self.at += 1;
        }
        Some(value)
    }

    /// The next `count` bits as a signed number (two's complement); none past the end.
    pub(super) fn signed(&mut self, count: u32) -> Option<i32> {
        let value = self.unsigned(count)?;
        Some(if count > 0 && value >> (count - 1) == 1 {
            (i64::from(value) - (1i64 << count)) as i32
        } else {
            value as i32
        })
    }
}

/// A little-endian `u16` at `at`.
pub(super) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// A little-endian `u32` at `at`.
pub(super) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// A little-endian `i16` at `at`, as a float.
pub(super) fn i16_at(bytes: &[u8], at: usize) -> Option<f32> {
    u16_at(bytes, at).map(|value| f32::from(value as i16))
}

/// The bytes a rectangle record takes: five bits that say how wide each of its four numbers is,
/// then the four, rounded up to whole bytes.
pub(super) fn rectangle_bytes(first: u8) -> usize {
    /// The bits of the width field, and of the first byte above it.
    const WIDTH_BITS: usize = 5;
    const ABOVE_WIDTH: u8 = 3;
    /// A rectangle's numbers.
    const NUMBERS: usize = 4;
    let width = usize::from(first >> ABOVE_WIDTH);
    (WIDTH_BITS + NUMBERS * width).div_ceil(BYTE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bit_fields_highest_first_and_signs_them() {
        // 1011 0001 1111 0000
        let mut bits = Bits::new(&[0b1011_0001, 0b1111_0000]);
        assert_eq!(bits.unsigned(4), Some(0b1011));
        assert_eq!(bits.signed(4), Some(1));
        assert_eq!(bits.signed(4), Some(-1));
        assert_eq!(bits.unsigned(0), Some(0));
        assert_eq!(bits.unsigned(4), Some(0));
        assert_eq!(bits.unsigned(1), None, "nothing past the end");
    }

    #[test]
    fn reads_numbers_and_rectangle_sizes() {
        let bytes = [0x34, 0x12, 0xFE, 0xFF, 0x00, 0x00];
        assert_eq!(u16_at(&bytes, 0), Some(0x1234));
        assert_eq!(i16_at(&bytes, 2), Some(-2.0));
        assert_eq!(u32_at(&bytes, 2), Some(0x0000_FFFE));
        assert_eq!(u32_at(&bytes, 3), None);
        // No bits a number: one byte. 15 bits a number: 5 + 60 bits, nine bytes.
        assert_eq!(rectangle_bytes(0), 1);
        assert_eq!(rectangle_bytes(15 << 3), 9);
    }
}

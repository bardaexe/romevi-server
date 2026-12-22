// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Reading a movie's bytes: whole values, strings, and bit-packed fields.

use super::{Refusal, TWIPS};

/// Reads a movie's bytes from a place onwards.
pub(super) struct Reader<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
}

impl Reader<'_> {
    pub(super) fn take(&mut self, length: usize, what: &'static str) -> Result<&[u8], Refusal> {
        let end = self
            .at
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len());
        let end = end.ok_or(Refusal::Truncated { what, at: self.at })?;
        let taken = &self.bytes[self.at..end];
        self.at = end;
        Ok(taken)
    }

    pub(super) fn u8(&mut self, what: &'static str) -> Result<u8, Refusal> {
        Ok(self.take(1, what)?[0])
    }

    pub(super) fn u16(&mut self, what: &'static str) -> Result<u16, Refusal> {
        let bytes = self.take(2, what)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    pub(super) fn u32(&mut self, what: &'static str) -> Result<u32, Refusal> {
        let bytes = self.take(4, what)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// The stage's rectangle (bit-packed: five bits of width, then four signed values in
    /// twips), as a size in pixels.
    pub(super) fn stage(&mut self) -> Result<(i32, i32), Refusal> {
        let mut bits = Bits::new(self, "the stage's size");
        let width = bits.take(5)? as u32;
        let mut value = || bits.signed(width);
        let (x_min, x_max, y_min, y_max) = (value()?, value()?, value()?, value()?);
        Ok(((x_max - x_min) / TWIPS, (y_max - y_min) / TWIPS))
    }

    /// A string up to its NUL.
    pub(super) fn text(&mut self, what: &'static str) -> Result<String, Refusal> {
        let rest = &self.bytes[self.at..];
        let length = rest
            .iter()
            .position(|byte| *byte == 0)
            .ok_or(Refusal::Truncated { what, at: self.at })?;
        let text = String::from_utf8_lossy(&rest[..length]).into_owned();
        self.at += length + 1;
        Ok(text)
    }
}

/// Bits read from a byte boundary, most significant first.
pub(super) struct Bits<'r, 'a> {
    reader: &'r mut Reader<'a>,
    what: &'static str,
    byte: u8,
    left: u32,
}

impl<'r, 'a> Bits<'r, 'a> {
    pub(super) fn new(reader: &'r mut Reader<'a>, what: &'static str) -> Self {
        Self {
            reader,
            what,
            byte: 0,
            left: 0,
        }
    }

    pub(super) fn take(&mut self, count: u32) -> Result<u64, Refusal> {
        let mut value = 0u64;
        for _ in 0..count {
            if self.left == 0 {
                self.byte = self.reader.u8(self.what)?;
                self.left = u8::BITS;
            }
            self.left -= 1;
            value = (value << 1) | u64::from((self.byte >> self.left) & 1);
        }
        Ok(value)
    }

    pub(super) fn signed(&mut self, count: u32) -> Result<i32, Refusal> {
        if count == 0 {
            return Ok(0);
        }
        let value = self.take(count)?;
        let shift = u64::BITS - count;
        Ok(((value << shift) as i64 >> shift) as i32)
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What of a picture differs from the one before: a rectangle, as the memory's header carries it.

use super::BYTES_PER_PIXEL;

/// A part of a picture, in its pixels: from `left` and `top` up to `right` and `bottom`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// The bits of one of the four numbers of a packed [`Part`]: 4K fits.
const PART_BITS: u32 = 16;

impl Part {
    /// All of a picture of `width` x `height`.
    pub fn whole(width: u32, height: u32) -> Self {
        Self {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        }
    }

    /// No pixel. Not all zeros, which says nothing.
    pub(super) const NONE: Self = Self {
        left: 1,
        top: 1,
        right: 1,
        bottom: 1,
    };

    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    /// The smallest part that holds both.
    pub(super) fn with(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub(super) fn packed(self) -> u64 {
        [self.left, self.top, self.right, self.bottom]
            .iter()
            .fold(0, |packed, side| packed << PART_BITS | u64::from(*side))
    }

    /// The part `packed` says of a picture of `width` x `height`; none when it says nothing, or
    /// what cannot be.
    pub(super) fn unpacked(packed: u64, width: u32, height: u32) -> Option<Self> {
        let side = |at: u32| (packed >> (PART_BITS * at)) as u32 & ((1 << PART_BITS) - 1);
        let part = Self {
            left: side(3),
            top: side(2),
            right: side(1),
            bottom: side(0),
        };
        (packed != 0 && part.right <= width.max(1) && part.bottom <= height.max(1)).then_some(part)
    }

    /// What of `new` differs from `old`, both rows of `width` pixels.
    pub(super) fn between(old: &[u8], new: &[u8], width: u32) -> Self {
        let row = width as usize * BYTES_PER_PIXEL;
        let mut part = Self::NONE;
        let rows = old.chunks_exact(row).zip(new.chunks_exact(row));
        for (y, (old, new)) in rows.enumerate() {
            if old == new {
                continue;
            }
            part = part.with(Self::of_row(old, new, y as u32));
        }
        part
    }

    /// What of row `y` differs, `old` and `new` being its pixels, which are not the same.
    pub(super) fn of_row(old: &[u8], new: &[u8], y: u32) -> Self {
        let (old, new) = (old.as_chunks::<4>().0, new.as_chunks::<4>().0);
        let differs = |(old, new): (&[u8; 4], &[u8; 4])| old != new;
        let left = old.iter().zip(new).position(differs).unwrap_or(0);
        let right = old.iter().zip(new).rposition(differs).unwrap_or(left) + 1;
        Self {
            left: left as u32,
            top: y,
            right: right as u32,
            bottom: y + 1,
        }
    }

    pub(super) fn has_row(&self, y: u32) -> bool {
        !self.is_empty() && (self.top..self.bottom).contains(&y)
    }
}

/// Whether anything in `bgra` (premultiplied BGRA) shows: a pixel not fully transparent. Stops
/// at the first.
pub fn shows(bgra: &[u8]) -> bool {
    let (words, rest) = bgra.as_chunks::<8>();
    // The alpha of two pixels in each eight bytes.
    words
        .iter()
        .any(|word| u64::from_le_bytes(*word) & 0xff00_0000_ff00_0000 != 0)
        || rest.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0)
}

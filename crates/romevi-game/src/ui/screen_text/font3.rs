// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`Font`, `font3`). Changed by the ROME VI
// contributors, 2026: the tag's places and flags named, split into its parts, names written out,
// a file of its own.

//! One `DefineFont3` tag of a movie: the font's name, each glyph's outline and character, and its
//! layout (ascent, descent, the advances and the kerning). A font without a layout cannot set
//! text, so it is not read.

use std::collections::HashMap;

use super::bits::{i16_at, rectangle_bytes, u16_at, u32_at};
use super::shape::{self, Outline};

/// A font of the movie, in font units (an em is [`EM`]), y down.
#[derive(Debug, Default)]
pub struct Font {
    pub name: String,
    /// Each glyph's character code, outlines and advance, in the same order.
    pub codes: Vec<u32>,
    pub outlines: Vec<Vec<Outline>>,
    pub advance: Vec<f32>,
    pub ascent: f32,
    pub descent: f32,
    /// What is added to the advance between two characters.
    pub kerning: HashMap<(u32, u32), f32>,
}

/// A font's em in font units: 1024 units of 20 twips each.
pub const EM: f32 = 20480.0;

/// Where the flags and the name's length are in the tag.
const FLAGS_AT: usize = 2;
const NAME_LENGTH_AT: usize = 4;
/// The flags: the font has a layout, its offsets are 32-bit, its codes 16-bit.
const HAS_LAYOUT: u8 = 0x80;
const WIDE_OFFSETS: u8 = 0x08;
const WIDE_CODES: u8 = 0x04;
/// The layout's three numbers before the advances: ascent, descent, leading.
const LAYOUT_HEAD: usize = 6;
/// The bytes of an advance.
const ADVANCE_BYTES: usize = 2;

/// How the tag's tables are laid out.
#[derive(Clone, Copy)]
struct Widths {
    offsets: bool,
    codes: bool,
}

impl Widths {
    fn offset_bytes(self) -> usize {
        if self.offsets { 4 } else { 2 }
    }

    fn code_bytes(self) -> usize {
        if self.codes { 2 } else { 1 }
    }

    /// The entry of the offset table at `index`.
    fn offset(self, tag: &[u8], table: usize, index: usize) -> Option<usize> {
        let at = table + index * self.offset_bytes();
        if self.offsets {
            u32_at(tag, at).map(|value| value as usize)
        } else {
            u16_at(tag, at).map(usize::from)
        }
    }

    /// The character code at `at`.
    fn code(self, tag: &[u8], at: usize) -> Option<u32> {
        if self.codes {
            u16_at(tag, at).map(u32::from)
        } else {
            tag.get(at).copied().map(u32::from)
        }
    }
}

/// One `DefineFont3` tag's body: the font, or none when it is cut short or has no layout.
pub fn read(tag: &[u8]) -> Option<Font> {
    let flags = *tag.get(FLAGS_AT)?;
    let widths = Widths {
        offsets: flags & WIDE_OFFSETS != 0,
        codes: flags & WIDE_CODES != 0,
    };
    let name_length = usize::from(*tag.get(NAME_LENGTH_AT)?);
    let name_at = NAME_LENGTH_AT + 1;
    let name = String::from_utf8_lossy(tag.get(name_at..name_at + name_length)?)
        .trim_end_matches('\0')
        .to_owned();
    let count_at = name_at + name_length;
    let count = usize::from(u16_at(tag, count_at)?);
    let table = count_at + 2;
    let mut outlines = Vec::with_capacity(count);
    for index in 0..count {
        let start = table + widths.offset(tag, table, index)?;
        outlines.push(shape::outlines(tag.get(start..)?)?);
    }
    let codes_at = table + widths.offset(tag, table, count)?;
    let codes = (0..count)
        .map(|index| widths.code(tag, codes_at + index * widths.code_bytes()))
        .collect::<Option<Vec<_>>>()?;
    if flags & HAS_LAYOUT == 0 {
        return None;
    }
    let mut font = Font {
        name,
        codes,
        outlines,
        ..Font::default()
    };
    let layout_at = codes_at + count * widths.code_bytes();
    let kerning_at = layout(tag, layout_at, count, &mut font)?;
    kerning(tag, kerning_at, widths, &mut font)?;
    Some(font)
}

/// The ascent, descent and advances at `at`, and the glyphs' bounds skipped: where the kerning
/// starts.
fn layout(tag: &[u8], at: usize, count: usize, font: &mut Font) -> Option<usize> {
    font.ascent = i16_at(tag, at)?;
    font.descent = i16_at(tag, at + 2)?;
    let advances = at + LAYOUT_HEAD;
    font.advance = (0..count)
        .map(|index| i16_at(tag, advances + index * ADVANCE_BYTES))
        .collect::<Option<_>>()?;
    let mut bounds = advances + count * ADVANCE_BYTES;
    for _ in 0..count {
        bounds += rectangle_bytes(*tag.get(bounds)?);
    }
    Some(bounds)
}

/// The kerning pairs at `at`; a tag that ends before them has none.
fn kerning(tag: &[u8], at: usize, widths: Widths, font: &mut Font) -> Option<()> {
    let Some(pairs) = u16_at(tag, at) else {
        return Some(());
    };
    let mut record = at + 2;
    let code_bytes = widths.code_bytes();
    for _ in 0..pairs {
        let first = widths.code(tag, record)?;
        let second = widths.code(tag, record + code_bytes)?;
        let adjustment = i16_at(tag, record + 2 * code_bytes)?;
        font.kerning.insert((first, second), adjustment);
        record += 2 * code_bytes + 2;
    }
    Some(())
}

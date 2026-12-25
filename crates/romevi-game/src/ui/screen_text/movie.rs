// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`fonts`). Changed by the ROME VI contributors, 2026:
// the header's and the tags' places and codes named, names written out, a file of its own.

//! A Scaleform movie (an uncompressed `GFX` or `FWS` file): its header, then its tags, of which
//! the `DefineFont3` ones are read ([`super::font3`]).

use super::bits::{rectangle_bytes, u16_at, u32_at};
use super::font3::{self, Font};

/// The signatures of an uncompressed movie: Scaleform's own and the plain one.
pub const SIGNATURES: [&[u8; 3]; 2] = [b"GFX", b"FWS"];
/// The signature, the version and the file's length come before the frame's rectangle.
const RECTANGLE_AT: usize = 8;
/// The frame rate and the frame count after the rectangle.
const FRAME_NUMBERS: usize = 4;
/// A tag's head: its code in the high ten bits, its length in the low six.
const CODE_SHIFT: u16 = 6;
const SHORT_LENGTH: u16 = 0x3F;
/// The short length that says a 32-bit length follows.
const LONG_LENGTH: usize = 0x3F;
/// The tags read: the movie's end, and a font with its layout.
const END: u16 = 0;
const DEFINE_FONT_3: u16 = 75;

/// Whether `bytes` start as an uncompressed movie.
pub fn is_movie(bytes: &[u8]) -> bool {
    SIGNATURES
        .iter()
        .any(|signature| bytes.starts_with(*signature))
}

/// Every `DefineFont3` font of a movie with a layout, or why there is none.
pub fn fonts(movie: &[u8]) -> Result<Vec<Font>, String> {
    if movie.len() <= RECTANGLE_AT || !is_movie(movie) {
        return Err("it is not an uncompressed movie".into());
    }
    let mut at = RECTANGLE_AT + rectangle_bytes(movie[RECTANGLE_AT]) + FRAME_NUMBERS;
    let mut found = Vec::new();
    while let Some(head) = u16_at(movie, at) {
        at += 2;
        let code = head >> CODE_SHIFT;
        let mut length = usize::from(head & SHORT_LENGTH);
        if length == LONG_LENGTH {
            length = u32_at(movie, at).ok_or("a tag runs past the end")? as usize;
            at += 4;
        }
        let body = movie
            .get(at..at.saturating_add(length))
            .ok_or("a tag runs past the end")?;
        match code {
            DEFINE_FONT_3 => found.extend(font3::read(body)),
            END => break,
            _ => {}
        }
        at += length;
    }
    if found.is_empty() {
        Err("there are no fonts in the movie".into())
    } else {
        Ok(found)
    }
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`FACES`, `wanted`, `Glyph`, `Face`, `Atlas`, `blank`,
// `pack`, `draw`). Changed by the ROME VI contributors, 2026: the shelf packing, a face's glyphs
// and the letters lent to the other faces split into their own steps, names written out, a file
// of its own.

//! The fonts drawn into pictures: the faces text can be set in, each glyph's place on a page of
//! [`PAGE_SIDE`] pixels square (white, its coverage as alpha), where it sits from the pen and how
//! far the pen goes on, and the faces' kerning. The largest em of [`EMS`] whose faces fit on
//! [`MOST_PAGES`] pages is taken.

use std::collections::HashMap;

use super::font3::{EM, Font};
use super::raster::{self, Placing};
use super::shape::Outline;

/// The faces text can be set in: the name a resource gives, and the end of the game's font name.
/// The monospaced face has only digits and signs of its own; its letters are lent by the first.
pub const FACES: [(&str, &str); 8] = [
    ("regular", "art_deco_regular"),
    ("bold", "art_deco_bold"),
    ("condensed", "art_deco_condensed_bold"),
    ("heavy", "art_deco_condensed_heavy"),
    ("mono", "art_deco_regular_monospaced"),
    ("round", "robin_pro_regular"),
    ("title", "pricedown"),
    ("script", "rage_italic"),
];

/// A page's side in pixels: the picture store takes at most 512 a side.
pub const PAGE_SIDE: usize = 512;
/// The most pages drawn.
pub const MOST_PAGES: usize = 8;
/// The ems tried, in pixels, largest first.
pub const EMS: [f32; 4] = [48.0, 40.0, 32.0, 24.0];
/// Pixels kept clear around each glyph on a page.
const PADDING: usize = 2;
/// The bytes of a pixel (white, the coverage as alpha), and where its alpha is.
const RGBA: usize = 4;
const ALPHA: usize = 3;

/// The characters drawn: printable ASCII, Latin-1 and the usual punctuation (dashes, quotes, the
/// bullet, the ellipsis and the euro sign).
fn wanted(code: u32) -> bool {
    /// Printable ASCII, and Latin-1's upper half.
    const ASCII: std::ops::RangeInclusive<u32> = 0x20..=0x7E;
    const LATIN_1: std::ops::RangeInclusive<u32> = 0xA0..=0xFF;
    const PUNCTUATION: [u32; 11] = [
        0x2013, 0x2014, 0x2018, 0x2019, 0x201A, 0x201C, 0x201D, 0x201E, 0x2022, 0x2026, 0x20AC,
    ];
    ASCII.contains(&code) || LATIN_1.contains(&code) || PUNCTUATION.contains(&code)
}

/// A drawn glyph: its page and place there (0 to 1), its size and where it sits from the pen on
/// the baseline, and how far the pen goes on, in pixels at its face's em.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub page: usize,
    /// Left, top, right and bottom on the page, 0 to 1.
    pub uv: [f32; 4],
    pub width: f32,
    pub height: f32,
    pub left: f32,
    pub top: f32,
    pub advance: f32,
}

/// A face drawn at `em` pixels.
#[derive(Debug)]
pub struct Face {
    pub name: &'static str,
    pub em: f32,
    pub ascent: f32,
    pub descent: f32,
    pub glyphs: HashMap<char, Glyph>,
    pub kerning: HashMap<(char, char), f32>,
}

/// The drawn faces and their pages (RGBA, [`Atlas::side`] square).
#[derive(Debug)]
pub struct Atlas {
    pub side: u32,
    pub pages: Vec<Vec<u8>>,
    pub faces: Vec<Face>,
}

impl Atlas {
    /// The face `name`, or the first one when it is not drawn.
    pub fn face(&self, name: &str) -> Option<&Face> {
        self.faces
            .iter()
            .find(|face| face.name == name)
            .or_else(|| self.faces.first())
    }
}

/// The faces drawn at the largest em of [`EMS`] that fits, or why none could be.
pub fn build(fonts: &[Font]) -> Result<Atlas, String> {
    EMS.iter()
        .find_map(|&em| pack(fonts, em, PAGE_SIDE, MOST_PAGES))
        .ok_or_else(|| "none of the fonts text needs is in the movie".into())
}

/// The pages being filled, shelf by shelf: a row of glyphs as high as its highest.
struct Packer {
    side: usize,
    most: usize,
    pages: Vec<Vec<u8>>,
    x: usize,
    y: usize,
    shelf: usize,
}

impl Packer {
    fn new(side: usize, most: usize) -> Self {
        Self {
            side,
            most,
            pages: vec![blank(side)],
            x: PADDING,
            y: PADDING,
            shelf: 0,
        }
    }

    /// A place for a box of `width` by `height`: its page and top left; none when the pages are
    /// full.
    fn place(&mut self, width: usize, height: usize) -> Option<(usize, usize, usize)> {
        if self.x + width + PADDING > self.side {
            (self.x, self.y, self.shelf) = (PADDING, self.y + self.shelf + PADDING, 0);
        }
        if self.y + height + PADDING > self.side {
            if self.pages.len() >= self.most || height + 2 * PADDING > self.side {
                return None;
            }
            self.pages.push(blank(self.side));
            (self.x, self.y, self.shelf) = (PADDING, PADDING, 0);
        }
        let place = (self.pages.len() - 1, self.x, self.y);
        self.x += width + PADDING;
        self.shelf = self.shelf.max(height);
        Some(place)
    }

    /// A glyph's coverage painted as alpha at `(x, y)` of `page`.
    fn paint(&mut self, page: usize, at: (usize, usize), size: (usize, usize), coverage: &[u8]) {
        let (width, height) = size;
        let side = self.side;
        let pixels = &mut self.pages[page];
        for row in 0..height {
            for column in 0..width {
                let pixel = ((at.1 + row) * side + at.0 + column) * RGBA;
                pixels[pixel + ALPHA] = coverage[row * width + column];
            }
        }
    }
}

/// A page: white, all of it see-through.
fn blank(side: usize) -> Vec<u8> {
    let mut pixels = vec![0u8; side * side * RGBA];
    for pixel in pixels.as_chunks_mut::<RGBA>().0 {
        pixel[..ALPHA].fill(u8::MAX);
    }
    pixels
}

/// The faces drawn at `em` into at most `most` pages of `side` square; none when they do not fit.
fn pack(fonts: &[Font], em: f32, side: usize, most: usize) -> Option<Atlas> {
    let mut packer = Packer::new(side, most);
    let mut faces = Vec::new();
    for (name, end) in FACES {
        if let Some(font) = font_named(fonts, end) {
            faces.push(draw_face(&mut packer, name, font, em)?);
        }
    }
    if faces.is_empty() {
        return None;
    }
    lend_letters(&mut faces);
    Some(Atlas {
        side: side as u32,
        pages: packer.pages,
        faces,
    })
}

/// The font whose name ends in `end` as a whole word (after an underscore, or all of it).
fn font_named<'a>(fonts: &'a [Font], end: &str) -> Option<&'a Font> {
    fonts.iter().find(|font| {
        let name = font.name.as_bytes();
        font.name.ends_with(end)
            && (name.len() == end.len() || name[name.len() - end.len() - 1] == b'_')
    })
}

/// One face: each wanted glyph drawn, and its kerning at `em`.
fn draw_face(packer: &mut Packer, name: &'static str, font: &Font, em: f32) -> Option<Face> {
    let scale = em / EM;
    let mut face = Face {
        name,
        em,
        ascent: font.ascent * scale,
        descent: font.descent * scale,
        glyphs: HashMap::new(),
        kerning: HashMap::new(),
    };
    for (index, &code) in font.codes.iter().enumerate() {
        let Some(character) = char::from_u32(code).filter(|_| wanted(code)) else {
            continue;
        };
        let advance = font.advance[index] * scale;
        let glyph = draw_glyph(packer, &font.outlines[index], advance, scale)?;
        face.glyphs.insert(character, glyph);
    }
    for (&(first, second), &adjustment) in &font.kerning {
        if let (Some(first), Some(second)) = (char::from_u32(first), char::from_u32(second)) {
            face.kerning.insert((first, second), adjustment * scale);
        }
    }
    Some(face)
}

/// One glyph on the pages; one without outlines (a space) only moves the pen. None when the
/// pages are full.
fn draw_glyph(
    packer: &mut Packer,
    outlines: &[Outline],
    advance: f32,
    scale: f32,
) -> Option<Glyph> {
    let empty = Glyph {
        page: 0,
        uv: [0.0; 4],
        width: 0.0,
        height: 0.0,
        left: 0.0,
        top: 0.0,
        advance,
    };
    let Some((x0, y0, x1, y1)) = bounds(outlines) else {
        return Some(empty);
    };
    let left = (x0 * scale).floor() - 1.0;
    let top = (y0 * scale).floor() - 1.0;
    let width = ((x1 * scale).ceil() - left + 1.0) as usize;
    let height = ((y1 * scale).ceil() - top + 1.0) as usize;
    let (page, x, y) = packer.place(width, height)?;
    let placing = Placing {
        scale,
        offset_x: -left,
        offset_y: -top,
    };
    let coverage = raster::coverage(outlines, placing, width, height);
    packer.paint(page, (x, y), (width, height), &coverage);
    let side = packer.side as f32;
    Some(Glyph {
        page,
        uv: [
            x as f32 / side,
            y as f32 / side,
            (x + width) as f32 / side,
            (y + height) as f32 / side,
        ],
        width: width as f32,
        height: height as f32,
        left,
        top,
        advance,
    })
}

/// The smallest box around every point of `outlines`; none without a point.
fn bounds(outlines: &[Outline]) -> Option<(f32, f32, f32, f32)> {
    let mut points = outlines.iter().flatten().peekable();
    points.peek()?;
    Some(points.fold(
        (f32::MAX, f32::MAX, f32::MIN, f32::MIN),
        |(x0, y0, x1, y1), &(x, y)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
    ))
}

/// A face without a letter (the monospaced one has only digits and signs) takes it from the
/// first face, the regular one.
fn lend_letters(faces: &mut [Face]) {
    let Some((first, rest)) = faces.split_first_mut() else {
        return;
    };
    for face in rest {
        let scale = face.em / first.em;
        for (&character, glyph) in &first.glyphs {
            let lacking = face
                .glyphs
                .get(&character)
                .is_none_or(|own| own.width == 0.0 && !character.is_whitespace());
            if lacking {
                let advance = glyph.advance * scale;
                face.glyphs.insert(character, Glyph { advance, ..*glyph });
            }
        }
    }
}

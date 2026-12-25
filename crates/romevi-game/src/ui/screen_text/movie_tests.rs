// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of reading a movie's fonts and drawing them, on movies made here, bit by bit: no game
//! data.

use super::atlas::{self, EMS, PAGE_SIDE};
use super::font3::EM;
use super::movie;

/// Bits written highest first, as a shape packs them.
#[derive(Default)]
struct BitWriter {
    bits: Vec<u8>,
}

impl BitWriter {
    fn put(&mut self, value: i64, count: u32) -> &mut Self {
        for bit in (0..count).rev() {
            self.bits.push(((value >> bit) & 1) as u8);
        }
        self
    }

    fn bytes(&self) -> Vec<u8> {
        self.bits
            .chunks(8)
            .map(|chunk| {
                chunk
                    .iter()
                    .enumerate()
                    .fold(0u8, |byte, (place, &bit)| byte | (bit << (7 - place)))
            })
            .collect()
    }
}

/// The bits of a coordinate in the shapes made here (two more than the edge's field says).
const COORDINATE_BITS: u32 = 14;

/// A shape's head (one fill bit, no line bits) and a move to `(x, y)` with fill style 1.
fn start(x: i64, y: i64) -> BitWriter {
    let mut bits = BitWriter::default();
    bits.put(1, 4).put(0, 4);
    bits.put(0, 1)
        .put(0b00011, 5)
        .put(i64::from(COORDINATE_BITS), 5);
    bits.put(x, COORDINATE_BITS)
        .put(y, COORDINATE_BITS)
        .put(1, 1);
    bits
}

/// A straight edge along one axis.
fn edge(bits: &mut BitWriter, dx: i64, dy: i64) {
    bits.put(1, 1)
        .put(1, 1)
        .put(i64::from(COORDINATE_BITS - 2), 4)
        .put(0, 1);
    if dx != 0 {
        bits.put(0, 1).put(dx, COORDINATE_BITS);
    } else {
        bits.put(1, 1).put(dy, COORDINATE_BITS);
    }
}

fn end(bits: &mut BitWriter) -> Vec<u8> {
    bits.put(0, 6);
    bits.bytes()
}

/// A square of `side` font units, its bottom left on the baseline.
fn square(side: i64) -> Vec<u8> {
    let mut bits = start(0, -side);
    for (dx, dy) in [(side, 0), (0, side), (-side, 0), (0, -side)] {
        edge(&mut bits, dx, dy);
    }
    end(&mut bits)
}

/// A curve from (0, 0) through the control (100, -200) to (200, 0), and back.
fn arch() -> Vec<u8> {
    let mut bits = start(0, 0);
    bits.put(1, 1)
        .put(0, 1)
        .put(i64::from(COORDINATE_BITS - 2), 4);
    bits.put(100, COORDINATE_BITS).put(-200, COORDINATE_BITS);
    bits.put(100, COORDINATE_BITS).put(200, COORDINATE_BITS);
    edge(&mut bits, -200, 0);
    end(&mut bits)
}

/// A glyph of a font made here.
struct Made {
    code: u16,
    shape: Vec<u8>,
    advance: i16,
}

/// A `DefineFont3` body: 16-bit offsets and codes, a layout when `layout`, and kerning pairs.
fn font(name: &str, glyphs: &[Made], kerning: &[(u16, u16, i16)], layout: bool) -> Vec<u8> {
    let flags = 0x04 | if layout { 0x80 } else { 0 };
    let mut tag = vec![1, 0, flags, 0, name.len() as u8];
    tag.extend(name.as_bytes());
    tag.extend((glyphs.len() as u16).to_le_bytes());
    let mut offset = 2 * (glyphs.len() as u16 + 1);
    for glyph in glyphs {
        tag.extend(offset.to_le_bytes());
        offset += glyph.shape.len() as u16;
    }
    tag.extend(offset.to_le_bytes());
    glyphs.iter().for_each(|glyph| tag.extend(&glyph.shape));
    glyphs
        .iter()
        .for_each(|glyph| tag.extend(glyph.code.to_le_bytes()));
    if layout {
        for number in [16000i16, 4000, 0] {
            tag.extend(number.to_le_bytes());
        }
        glyphs
            .iter()
            .for_each(|glyph| tag.extend(glyph.advance.to_le_bytes()));
        tag.extend(vec![0u8; glyphs.len()]);
        tag.extend((kerning.len() as u16).to_le_bytes());
        for (first, second, adjustment) in kerning {
            tag.extend(first.to_le_bytes());
            tag.extend(second.to_le_bytes());
            tag.extend(adjustment.to_le_bytes());
        }
    }
    tag
}

/// A movie of these `DefineFont3` bodies, each with a long tag head, then the end tag.
fn movie_of(fonts: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = b"GFX\x0a\0\0\0\0".to_vec();
    bytes.push(0);
    bytes.extend([0, 24, 1, 0]);
    for body in fonts {
        bytes.extend(((75u16 << 6) | 0x3F).to_le_bytes());
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
    }
    bytes.extend([0, 0]);
    bytes
}

fn letters(side: i64) -> Vec<Made> {
    vec![
        Made {
            code: u16::from(b'A'),
            shape: square(side),
            advance: 1200,
        },
        Made {
            code: u16::from(b' '),
            shape: vec![0x10, 0x00],
            advance: 600,
        },
        Made {
            code: u16::from(b'7'),
            shape: square(side / 2),
            advance: 900,
        },
    ]
}

#[test]
fn reads_a_font_its_outlines_and_its_layout() {
    let bytes = movie_of(&[font(
        "x_art_deco_regular",
        &letters(1000),
        &[(65, 65, -100)],
        true,
    )]);
    let fonts = movie::fonts(&bytes).unwrap();
    assert_eq!(fonts.len(), 1);
    let font = &fonts[0];
    assert_eq!(font.name, "x_art_deco_regular");
    assert_eq!(font.codes, vec![65, 32, 55]);
    assert_eq!(
        font.outlines[0],
        vec![vec![
            (0.0, -1000.0),
            (1000.0, -1000.0),
            (1000.0, 0.0),
            (0.0, 0.0),
            (0.0, -1000.0)
        ]]
    );
    assert!(font.outlines[1].is_empty(), "a space has no outline");
    assert_eq!((font.ascent, font.descent), (16000.0, 4000.0));
    assert_eq!(font.advance, vec![1200.0, 600.0, 900.0]);
    assert_eq!(font.kerning.get(&(65, 65)), Some(&-100.0));
}

#[test]
fn cuts_a_curve_into_straight_steps() {
    let glyph = Made {
        code: u16::from(b'n'),
        shape: arch(),
        advance: 300,
    };
    let bytes = movie_of(&[font("arch", &[glyph], &[], true)]);
    let outline = &movie::fonts(&bytes).unwrap()[0].outlines[0][0];
    // The start, four steps of the curve, and the edge back.
    assert_eq!(outline.len(), 6);
    assert_eq!(
        outline[2],
        (100.0, -100.0),
        "the curve's middle is half way to its control"
    );
    assert_eq!(outline[4], (200.0, 0.0));
    assert_eq!(outline[5], (0.0, 0.0));
}

#[test]
fn leaves_out_a_font_without_a_layout_and_refuses_what_is_no_movie() {
    let bytes = movie_of(&[font("x_art_deco_regular", &letters(1000), &[], false)]);
    assert!(movie::fonts(&bytes).is_err(), "no font with a layout");
    assert!(
        movie::fonts(b"CWS\x0a....").is_err(),
        "a compressed movie is not read"
    );
    assert!(movie::fonts(b"GFX").is_err());
    let mut cut = movie_of(&[font("x_art_deco_regular", &letters(1000), &[], true)]);
    cut.truncate(cut.len() - 8);
    assert!(movie::fonts(&cut).is_err(), "a tag that runs past the end");
}

#[test]
fn draws_the_glyphs_onto_a_page_at_the_largest_em() {
    let bytes = movie_of(&[font(
        "x_art_deco_regular",
        &letters(4000),
        &[(65, 65, -100)],
        true,
    )]);
    let atlas = atlas::build(&movie::fonts(&bytes).unwrap()).unwrap();
    assert_eq!(atlas.side as usize, PAGE_SIDE);
    assert_eq!(atlas.pages.len(), 1);
    let face = atlas.face("regular").unwrap();
    assert_eq!(face.em, EMS[0]);
    let glyph = face.glyphs[&'A'];
    // 4000 units at 48 px an em is 9.4 px: the square and a pixel's margin each side.
    assert!((11.0..=13.0).contains(&glyph.width), "{glyph:?}");
    assert!((glyph.advance - 1200.0 * EMS[0] / EM).abs() < 1e-4);
    let x = (glyph.uv[0] * atlas.side as f32) as usize + glyph.width as usize / 2;
    let y = (glyph.uv[1] * atlas.side as f32) as usize + glyph.height as usize / 2;
    let middle = (y * atlas.side as usize + x) * 4;
    assert_eq!(
        &atlas.pages[glyph.page][middle..middle + 4],
        &[255, 255, 255, 255]
    );
    assert_eq!(
        atlas.pages[glyph.page][3], 0,
        "the page's corner is see-through"
    );
    assert_eq!(face.glyphs[&' '].width, 0.0);
    assert!(face.kerning[&('A', 'A')] < 0.0);
}

#[test]
fn a_face_is_found_by_a_whole_word_and_lends_its_letters() {
    let named = |name: &str| movie_of(&[font(name, &letters(1000), &[], true)]);
    let not_a_word = movie::fonts(&named("xart_deco_regular")).unwrap();
    assert!(
        atlas::build(&not_a_word).is_err(),
        "a name that is no whole word's end"
    );
    let digits = vec![Made {
        code: u16::from(b'7'),
        shape: square(800),
        advance: 1000,
    }];
    let bytes = movie_of(&[
        font("x_art_deco_regular", &letters(1000), &[], true),
        font("x_art_deco_regular_monospaced", &digits, &[], true),
    ]);
    let atlas = atlas::build(&movie::fonts(&bytes).unwrap()).unwrap();
    let (regular, mono) = (atlas.face("regular").unwrap(), atlas.face("mono").unwrap());
    assert_eq!(
        mono.glyphs[&'A'], regular.glyphs[&'A'],
        "its letters are the regular face's"
    );
    assert_ne!(
        mono.glyphs[&'7'], regular.glyphs[&'7'],
        "its digits are its own"
    );
    assert_eq!(
        atlas.face("script").unwrap().name,
        "regular",
        "a face not drawn is the first"
    );
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/screen_text.rs` (`Align`, `Text`, `Quad`, `advance`, `line_width`,
// `lines`, `width`, `layout`). Changed by the ROME VI contributors, 2026: the bounds of a text
// named here, the kerning read in one place, names written out, a file of its own.

//! A text laid out in a face: its lines (its own breaks, and words carried on past its wrap
//! width), each line placed by its alignment, and one quad a letter, on a screen taken as
//! [`SCREEN_WIDTH`] by [`SCREEN_HEIGHT`] (16:9).

use super::atlas::{Face, Glyph};

/// The screen text is laid out on, in pixels.
pub const SCREEN_WIDTH: f32 = 1920.0;
pub const SCREEN_HEIGHT: f32 = 1080.0;
/// A text's em in pixels of that screen: the smallest, the largest, and when none is given.
pub const MIN_SIZE: f32 = 4.0;
pub const MAX_SIZE: f32 = 256.0;
pub const DEFAULT_SIZE: f32 = 32.0;
/// Where a text is when no place is given: the middle of the screen.
pub const DEFAULT_PLACE: f32 = 0.5;
/// What a character the face lacks is drawn as.
const MISSING: char = '?';

/// Where a line is from its text's `x`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Its start is at `x`.
    #[default]
    Left,
    /// Its middle is.
    Centre,
    /// Its end is.
    Right,
}

/// One text: where (0 to 1 from the top left: where its first line's top starts), how large
/// (its em in pixels of a 1080 high screen), its face, colour (red, green, blue, alpha), its
/// alignment, the width its lines wrap at (0 to 1 of the screen; 0: none), and an outline or a
/// shadow.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub face: &'static str,
    pub colour: [u8; 4],
    pub align: Align,
    pub wrap: f32,
    pub outline: bool,
    pub shadow: bool,
}

impl Default for Text {
    fn default() -> Self {
        Text {
            text: String::new(),
            x: DEFAULT_PLACE,
            y: DEFAULT_PLACE,
            size: DEFAULT_SIZE,
            face: super::atlas::FACES[0].0,
            colour: [u8::MAX; 4],
            align: Align::Left,
            wrap: 0.0,
            outline: false,
            shadow: false,
        }
    }
}

/// A letter to draw: its middle and size on the screen (0 to 1), and its place in the pages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub page: usize,
    pub uv: [f32; 4],
}

/// The glyph a character is drawn with: its own, or the face's [`MISSING`] one.
fn glyph(face: &Face, character: char) -> Option<&Glyph> {
    face.glyphs
        .get(&character)
        .or_else(|| face.glyphs.get(&MISSING))
}

/// What is added to the pen between `previous` and `character`, in the face's pixels.
fn kerning(face: &Face, previous: Option<char>, character: char) -> f32 {
    previous
        .and_then(|previous| face.kerning.get(&(previous, character)))
        .copied()
        .unwrap_or(0.0)
}

/// How wide a line is, in pixels at `scale` times the face's em.
fn line_width(face: &Face, line: &str, scale: f32) -> f32 {
    let mut previous = None;
    line.chars()
        .map(|character| {
            let step = glyph(face, character).map_or(0.0, |glyph| glyph.advance)
                + kerning(face, previous, character);
            previous = Some(character);
            step * scale
        })
        .sum()
}

/// The text's lines: its own breaks, and words carried to the next line past `wrap` pixels (0:
/// none).
fn lines(face: &Face, text: &str, scale: f32, wrap: f32) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split('\n') {
        if wrap <= 0.0 {
            out.push(part.to_owned());
            continue;
        }
        let mut line = String::new();
        for word in part.split(' ') {
            let tried = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && line_width(face, &tried, scale) > wrap {
                out.push(std::mem::replace(&mut line, word.to_owned()));
            } else {
                line = tried;
            }
        }
        out.push(line);
    }
    out
}

/// How wide the text's longest line is, 0 to 1 of the screen's width.
pub fn width(face: &Face, text: &Text) -> f32 {
    let scale = text.size / face.em;
    lines(face, &text.text, scale, text.wrap * SCREEN_WIDTH)
        .iter()
        .map(|line| line_width(face, line, scale))
        .fold(0.0, f32::max)
        / SCREEN_WIDTH
}

/// The letters of a text, `dx` and `dy` pixels off its place.
pub fn layout(face: &Face, text: &Text, dx: f32, dy: f32) -> Vec<Quad> {
    let scale = text.size / face.em;
    let step = (face.ascent + face.descent) * scale;
    let mut out = Vec::new();
    for (row, line) in lines(face, &text.text, scale, text.wrap * SCREEN_WIDTH)
        .iter()
        .enumerate()
    {
        let width = line_width(face, line, scale);
        let start = match text.align {
            Align::Left => 0.0,
            Align::Centre => width / 2.0,
            Align::Right => width,
        };
        let mut pen = text.x * SCREEN_WIDTH + dx - start;
        let baseline = text.y * SCREEN_HEIGHT + dy + face.ascent * scale + row as f32 * step;
        let mut previous = None;
        for character in line.chars() {
            pen += kerning(face, previous, character) * scale;
            if let Some(glyph) = glyph(face, character) {
                if glyph.width > 0.0 {
                    out.push(quad(glyph, pen, baseline, scale));
                }
                pen += glyph.advance * scale;
            }
            previous = Some(character);
        }
    }
    out
}

/// A glyph's quad with the pen at `pen` on the line at `baseline`.
fn quad(glyph: &Glyph, pen: f32, baseline: f32, scale: f32) -> Quad {
    let (left, top) = (pen + glyph.left * scale, baseline + glyph.top * scale);
    let (width, height) = (glyph.width * scale, glyph.height * scale);
    Quad {
        x: (left + width / 2.0) / SCREEN_WIDTH,
        y: (top + height / 2.0) / SCREEN_HEIGHT,
        width: width / SCREEN_WIDTH,
        height: height / SCREEN_HEIGHT,
        page: glyph.page,
        uv: glyph.uv,
    }
}

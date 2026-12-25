// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`shape`). Changed by the ROME VI contributors, 2026:
// the record's flags and field widths named, the curve's steps a constant, names written out,
// a file of its own.

//! A glyph's outline: the movie's `SHAPE` record (style counts, then edge and style records, bit
//! packed), read into closed outlines of points in font units, y down. Quadratic curves are cut
//! into straight steps; a record that brings new styles (which a glyph never has) is refused.

use super::bits::Bits;

/// A point in font units.
pub type Point = (f32, f32);
/// One closed outline of a glyph.
pub type Outline = Vec<Point>;

/// The bits of the fill and line style counts at a shape's start.
const STYLE_COUNT_BITS: u32 = 4;
/// The bits of a style record's flags.
const FLAG_BITS: u32 = 5;
/// The style record's flags: a move of the pen, the two fill styles, the line style, new styles.
const MOVE_TO: u32 = 1;
const FILL_0: u32 = 2;
const FILL_1: u32 = 4;
const LINE: u32 = 8;
const NEW_STYLES: u32 = 16;
/// The bits of a move's coordinate width.
const MOVE_BITS: u32 = 5;
/// The bits of an edge's coordinate width, and what is added to it.
const EDGE_BITS: u32 = 4;
const EDGE_BITS_ADDED: u32 = 2;
/// Where a curve is cut into straight steps, from its start (0) to its end (1).
const CURVE_STEPS: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

/// The pen while a shape is read: where it is, the outline it draws and those it closed.
#[derive(Default)]
struct Pen {
    x: i32,
    y: i32,
    now: Outline,
    done: Vec<Outline>,
}

impl Pen {
    /// A new outline from `(x, y)`; the one drawn so far is kept if it has an edge.
    fn move_to(&mut self, x: i32, y: i32) {
        (self.x, self.y) = (x, y);
        self.close();
        self.now = vec![(x as f32, y as f32)];
    }

    fn line_by(&mut self, dx: i32, dy: i32) {
        self.x += dx;
        self.y += dy;
        self.now.push((self.x as f32, self.y as f32));
    }

    /// A quadratic curve through the control point to the anchor, as straight steps.
    fn curve_to(&mut self, control: (i32, i32), anchor: (i32, i32)) {
        let (x0, y0) = (self.x as f32, self.y as f32);
        let (cx, cy) = (control.0 as f32, control.1 as f32);
        let (ax, ay) = (anchor.0 as f32, anchor.1 as f32);
        for t in CURVE_STEPS {
            let u = 1.0 - t;
            self.now.push((
                u * u * x0 + 2.0 * u * t * cx + t * t * ax,
                u * u * y0 + 2.0 * u * t * cy + t * t * ay,
            ));
        }
        (self.x, self.y) = anchor;
    }

    fn close(&mut self) {
        if self.now.len() > 1 {
            self.done.push(std::mem::take(&mut self.now));
        }
    }
}

/// A glyph's `SHAPE`: its outlines; none when the record is cut short or brings new styles.
pub fn outlines(record: &[u8]) -> Option<Vec<Outline>> {
    let mut bits = Bits::new(record);
    let fill_bits = bits.unsigned(STYLE_COUNT_BITS)?;
    let line_bits = bits.unsigned(STYLE_COUNT_BITS)?;
    let mut pen = Pen::default();
    loop {
        let is_edge = bits.unsigned(1)? == 1;
        if !is_edge {
            let flags = bits.unsigned(FLAG_BITS)?;
            if flags == 0 {
                break;
            }
            style(&mut bits, &mut pen, flags, fill_bits, line_bits)?;
        } else if bits.unsigned(1)? == 1 {
            straight(&mut bits, &mut pen)?;
        } else {
            curved(&mut bits, &mut pen)?;
        }
    }
    pen.close();
    Some(pen.done)
}

/// A style record: a move of the pen, and the style indexes skipped.
fn style(bits: &mut Bits, pen: &mut Pen, flags: u32, fill_bits: u32, line_bits: u32) -> Option<()> {
    if flags & MOVE_TO != 0 {
        let width = bits.unsigned(MOVE_BITS)?;
        let x = bits.signed(width)?;
        let y = bits.signed(width)?;
        pen.move_to(x, y);
    }
    for (flag, width) in [(FILL_0, fill_bits), (FILL_1, fill_bits), (LINE, line_bits)] {
        if flags & flag != 0 {
            bits.unsigned(width)?;
        }
    }
    (flags & NEW_STYLES == 0).then_some(())
}

/// A straight edge: a general line, or a vertical or horizontal one.
fn straight(bits: &mut Bits, pen: &mut Pen) -> Option<()> {
    let width = bits.unsigned(EDGE_BITS)? + EDGE_BITS_ADDED;
    let general = bits.unsigned(1)? == 1;
    if general {
        let dx = bits.signed(width)?;
        let dy = bits.signed(width)?;
        pen.line_by(dx, dy);
    } else if bits.unsigned(1)? == 1 {
        let dy = bits.signed(width)?;
        pen.line_by(0, dy);
    } else {
        let dx = bits.signed(width)?;
        pen.line_by(dx, 0);
    }
    Some(())
}

/// A curved edge: the control point and the anchor, each from the one before.
fn curved(bits: &mut Bits, pen: &mut Pen) -> Option<()> {
    let width = bits.unsigned(EDGE_BITS)? + EDGE_BITS_ADDED;
    let control = (pen.x + bits.signed(width)?, pen.y + bits.signed(width)?);
    let anchor = (
        control.0 + bits.signed(width)?,
        control.1 + bits.signed(width)?,
    );
    pen.curve_to(control, anchor);
    Some(())
}

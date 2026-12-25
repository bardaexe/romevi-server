// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`coverage`). Changed by the ROME VI contributors,
// 2026: the place and scale given as one value, names written out, a file of its own.

//! A glyph drawn into pixels: how much of each pixel its outlines cover, 0 to 255, by the
//! even-odd rule, from a few samples a pixel each way.

use super::shape::Outline;

/// Samples a pixel each way: 16 a pixel.
const SAMPLES: usize = 4;

/// Where a glyph's outlines land in its box of pixels: `pixel = unit * scale + offset`.
#[derive(Clone, Copy, Debug)]
pub struct Placing {
    pub scale: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

/// The coverage of a `width` by `height` box, a byte a pixel, row by row.
pub fn coverage(outlines: &[Outline], placing: Placing, width: usize, height: usize) -> Vec<u8> {
    let mut sums = vec![0u16; width * height];
    let mut crossings = Vec::new();
    for row in 0..height * SAMPLES {
        let y = (row as f32 + 0.5) / SAMPLES as f32;
        crossings.clear();
        for outline in outlines {
            crossed(outline, placing, y, &mut crossings);
        }
        crossings.sort_by(f32::total_cmp);
        for [from, to] in crossings.as_chunks::<2>().0 {
            let sample =
                |x: f32| ((x * SAMPLES as f32).round().max(0.0) as usize).min(width * SAMPLES);
            for column in sample(*from)..sample(*to) {
                sums[(row / SAMPLES) * width + column / SAMPLES] += 1;
            }
        }
    }
    let full = (SAMPLES * SAMPLES) as u32;
    sums.iter()
        .map(|&sum| (u32::from(sum) * u32::from(u8::MAX) / full).min(u32::from(u8::MAX)) as u8)
        .collect()
}

/// Where the edges of `outline` cross the line at `y`, in pixels across.
fn crossed(outline: &Outline, placing: Placing, y: f32, crossings: &mut Vec<f32>) {
    for (index, &(x0, y0)) in outline.iter().enumerate() {
        let (x1, y1) = outline[(index + 1) % outline.len()];
        let from = y0 * placing.scale + placing.offset_y;
        let to = y1 * placing.scale + placing.offset_y;
        if (from <= y) != (to <= y) {
            let across = (y - from) / (to - from) * (x1 - x0) * placing.scale;
            crossings.push(x0 * placing.scale + placing.offset_x + across);
        }
    }
}

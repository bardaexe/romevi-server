// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A frame of the game's picture as the encoder takes it: scaled to the recording's size by
//! taking the nearest pixel, and made NV12 (a plane of luma, then one of interleaved blue and red
//! chroma at half the size each way), in BT.601's limited range for H.264 or JFIF's full range
//! for JPEG ([`Range`]).

use crate::pages::photo::rgba_of;
use crate::pages::screen_grab::View;

/// A pixel of the back buffers read: four bytes.
const PIXEL_BYTES: usize = 4;
/// Chroma is offset by half the range, in both ranges.
const CHROMA_OFFSET: i32 = 128;

/// The weights of red, green and blue in luma and in blue and red chroma, in 8-bit fixed point,
/// and luma's offset.
struct Weights {
    luma: [i32; 3],
    luma_offset: i32,
    blue: [i32; 3],
    red: [i32; 3],
}

/// BT.601 limited range (ITU-R BT.601, the usual integer form): luma 16 to 235, what an H.264
/// decoder expects.
const VIDEO_WEIGHTS: Weights = Weights {
    luma: [66, 129, 25],
    luma_offset: 16,
    blue: [-38, -74, 112],
    red: [112, -94, -18],
};

/// JFIF's full range (BT.601's weights over 0 to 255): what a JPEG decoder expects.
const FULL_WEIGHTS: Weights = Weights {
    luma: [77, 150, 29],
    luma_offset: 0,
    blue: [-43, -85, 128],
    red: [128, -107, -21],
};

/// The range a picture is made in, for the encoder that takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Range {
    /// Limited (studio) range, for H.264.
    Video,
    /// Full range, for JPEG.
    Full,
}

impl Range {
    fn weights(self) -> &'static Weights {
        match self {
            Range::Video => &VIDEO_WEIGHTS,
            Range::Full => &FULL_WEIGHTS,
        }
    }
}
/// The fixed point's rounding and shift.
const ROUND: i32 = 128;
const SHIFT: u32 = 8;

/// The size a `width` by `height` picture is recorded at, at most `most_width` wide: scaled down
/// by a whole step, as photos are, and made even each way (NV12 needs it).
pub(crate) fn recorded_size(width: u32, height: u32, most_width: u32) -> (u32, u32) {
    let step = width.div_ceil(most_width.max(1)).max(1);
    let even = |value: u32| (value / step).max(2) & !1;
    (even(width), even(height))
}

fn weigh(weights: [i32; 3], rgb: [u8; 4]) -> i32 {
    let [red, green, blue, _] = rgb.map(i32::from);
    (weights[0] * red + weights[1] * green + weights[2] * blue + ROUND) >> SHIFT
}

fn clamp(value: i32) -> u8 {
    value.clamp(0, i32::from(u8::MAX)) as u8
}

/// The pixel of `view` nearest to (`x`, `y`) of a `width` by `height` picture, as RGBA.
fn nearest(view: &View<'_>, (x, y): (u32, u32), (width, height): (u32, u32)) -> [u8; 4] {
    let source_x = (u64::from(x) * u64::from(view.width) / u64::from(width)) as usize;
    let source_y = (u64::from(y) * u64::from(view.height) / u64::from(height)) as usize;
    let at = source_y * view.pitch + source_x * PIXEL_BYTES;
    match view.rows.get(at..at + PIXEL_BYTES) {
        Some(pixel) => rgba_of(view.layout, pixel),
        None => [0, 0, 0, u8::MAX],
    }
}

/// `view` as a `width` by `height` NV12 picture (both even) in `range`.
pub(crate) fn nv12(view: &View<'_>, width: u32, height: u32, range: Range) -> Vec<u8> {
    let weights = range.weights();
    let size = (width, height);
    let (columns, rows) = (width as usize, height as usize);
    let mut bytes = vec![0u8; columns * rows * 3 / 2];
    let (luma, chroma) = bytes.split_at_mut(columns * rows);
    for y in 0..height {
        for x in 0..width {
            let rgb = nearest(view, (x, y), size);
            luma[y as usize * columns + x as usize] =
                clamp(weigh(weights.luma, rgb) + weights.luma_offset);
            if x % 2 == 0 && y % 2 == 0 {
                let at = (y as usize / 2) * columns + x as usize;
                chroma[at] = clamp(weigh(weights.blue, rgb) + CHROMA_OFFSET);
                chroma[at + 1] = clamp(weigh(weights.red, rgb) + CHROMA_OFFSET);
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::photo::Layout;

    /// The bytes of a row of the pictures read here.
    const PITCH: usize = 256;

    #[test]
    fn a_picture_is_scaled_by_whole_steps_and_kept_even() {
        assert_eq!(recorded_size(1920, 1080, 640), (640, 360));
        assert_eq!(recorded_size(2560, 1440, 1280), (1280, 720));
        assert_eq!(recorded_size(1366, 768, 640), (454, 256));
        assert_eq!(recorded_size(3, 3, 640), (2, 2));
    }

    /// Two pixels wide, two high: white on the left, red on the right (BGRA).
    fn white_and_red() -> Vec<u8> {
        let pitch = PITCH;
        let mut rows = vec![0u8; pitch * 2];
        for y in 0..2 {
            rows[y * pitch..y * pitch + 4].copy_from_slice(&[255, 255, 255, 0]);
            rows[y * pitch + 4..y * pitch + 8].copy_from_slice(&[0, 0, 255, 0]);
        }
        rows
    }

    fn view(rows: &[u8]) -> View<'_> {
        View {
            width: 2,
            height: 2,
            pitch: PITCH,
            layout: Layout::Bgra8,
            rows,
        }
    }

    #[test]
    fn colours_become_bt601_luma_and_chroma() {
        let rows = white_and_red();
        let picture = nv12(&view(&rows), 2, 2, Range::Video);
        assert_eq!(picture.len(), 6);
        // White is 235 in luma, red 82; the chroma is the top-left pixel's: white's, neutral.
        assert_eq!(&picture[..4], [235, 82, 235, 82]);
        assert_eq!(&picture[4..], [128, 128]);
    }

    #[test]
    fn full_range_makes_white_255_and_grey_neutral() {
        let rows = white_and_red();
        let picture = nv12(&view(&rows), 2, 2, Range::Full);
        // White is 255 in luma, red 77 (its weight); white's chroma is neutral.
        assert_eq!(&picture[..4], [255, 77, 255, 77]);
        assert_eq!(&picture[4..], [128, 128]);
    }
}

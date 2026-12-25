// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A frame of the game's picture as the encoder takes it: scaled to the recording's size by
//! taking the nearest pixel, and made NV12 (a plane of luma, then one of interleaved blue and red
//! chroma at half the size each way), in BT.601's limited range.

use crate::pages::photo::rgba_of;
use crate::pages::screen_grab::View;

/// A pixel of the back buffers read: four bytes.
const PIXEL_BYTES: usize = 4;
/// BT.601 limited range, in 8-bit fixed point (ITU-R BT.601, the usual integer form): luma's
/// weights of red, green and blue, and its offset.
const Y_WEIGHTS: [i32; 3] = [66, 129, 25];
const Y_OFFSET: i32 = 16;
/// Blue chroma's weights, and red chroma's; both are offset by half the range.
const U_WEIGHTS: [i32; 3] = [-38, -74, 112];
const V_WEIGHTS: [i32; 3] = [112, -94, -18];
const CHROMA_OFFSET: i32 = 128;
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

/// `view` as a `width` by `height` NV12 picture (both even).
pub(crate) fn nv12(view: &View<'_>, width: u32, height: u32) -> Vec<u8> {
    let size = (width, height);
    let (columns, rows) = (width as usize, height as usize);
    let mut bytes = vec![0u8; columns * rows * 3 / 2];
    let (luma, chroma) = bytes.split_at_mut(columns * rows);
    for y in 0..height {
        for x in 0..width {
            let rgb = nearest(view, (x, y), size);
            luma[y as usize * columns + x as usize] = clamp(weigh(Y_WEIGHTS, rgb) + Y_OFFSET);
            if x % 2 == 0 && y % 2 == 0 {
                let at = (y as usize / 2) * columns + x as usize;
                chroma[at] = clamp(weigh(U_WEIGHTS, rgb) + CHROMA_OFFSET);
                chroma[at + 1] = clamp(weigh(V_WEIGHTS, rgb) + CHROMA_OFFSET);
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::photo::Layout;

    #[test]
    fn a_picture_is_scaled_by_whole_steps_and_kept_even() {
        assert_eq!(recorded_size(1920, 1080, 640), (640, 360));
        assert_eq!(recorded_size(2560, 1440, 1280), (1280, 720));
        assert_eq!(recorded_size(1366, 768, 640), (454, 256));
        assert_eq!(recorded_size(3, 3, 640), (2, 2));
    }

    #[test]
    fn colours_become_bt601_luma_and_chroma() {
        // Two pixels wide, two high: white on the left, red on the right (BGRA).
        let pitch = 256;
        let mut rows = vec![0u8; pitch * 2];
        for y in 0..2 {
            rows[y * pitch..y * pitch + 4].copy_from_slice(&[255, 255, 255, 0]);
            rows[y * pitch + 4..y * pitch + 8].copy_from_slice(&[0, 0, 255, 0]);
        }
        let view = View {
            width: 2,
            height: 2,
            pitch,
            layout: Layout::Bgra8,
            rows: &rows,
        };
        let picture = nv12(&view, 2, 2);
        assert_eq!(picture.len(), 6);
        // White is 235 in luma, red 82; the chroma is the top-left pixel's: white's, neutral.
        assert_eq!(&picture[..4], [235, 82, 235, 82]);
        assert_eq!(&picture[4..], [128, 128]);
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The ROME VI mark and name, made as large as the frame needs them.

use super::paint::{PIXEL_BYTES, Picture};

/// The mark, as the page has it.
pub(super) const MARK: &[u8] = include_bytes!("../../../assets/logo.png");
/// "ROME VI" as the page writes it beside the mark, in white: Schibsted Grotesk, bold, 20 pixels, on a line
/// of 28; here four times as large.
pub(super) const NAME: &[u8] = include_bytes!("../../../assets/wordmark.png");

const LARGEST: f32 = 255.0;

/// A picture's pixel while it is resized: premultiplied BGRA, from 0 to 1.
type Pixel = [f32; PIXEL_BYTES];

/// One of the marks, `height` pixels tall.
pub(super) fn mark(png: &[u8], height: f32) -> Option<Picture> {
    let (pixels, width, tall) = decoded(png)?;
    let height = (height as usize).max(1);
    let to = (width * height + tall / 2) / tall;
    // Its rows, then its columns, laid down as rows for that.
    let narrow = turned(&resized(&pixels, width, to), to);
    let small = turned(&resized(&narrow, tall, height), height);
    let byte = |share: f32| (share * LARGEST).round() as u8;
    Some(Picture {
        width: to,
        height,
        pixels: small.iter().flat_map(|pixel| pixel.map(byte)).collect(),
    })
}

/// A PNG of ours (gray, or colours with their opacity, 8 bits), with its width and height.
fn decoded(png: &[u8]) -> Option<(Vec<Pixel>, usize, usize)> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .ok()?;
    let mut bytes = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut bytes).ok()?;
    let bytes = &bytes[..info.buffer_size()];
    let share = |byte: u8| f32::from(byte) / LARGEST;
    let pixels = match info.color_type {
        png::ColorType::Grayscale => bytes.iter().map(|gray| [share(*gray); 4]).collect(),
        png::ColorType::Rgba => {
            let premultiplied = |pixel: &[u8; 4]| {
                let [red, green, blue, opaque] = pixel.map(share);
                [blue * opaque, green * opaque, red * opaque, opaque]
            };
            bytes.as_chunks().0.iter().map(premultiplied).collect()
        }
        _ => return None,
    };
    Some((pixels, info.width as usize, info.height as usize))
}

/// Rows of `width` pixels made `to` wide: each new pixel from all it covers, the nearest most.
fn resized(pixels: &[Pixel], width: usize, to: usize) -> Vec<Pixel> {
    let step = width as f32 / to as f32;
    let reach = step.max(1.0);
    let mut made = Vec::with_capacity(pixels.len() / width * to);
    for row in pixels.chunks_exact(width) {
        for column in 0..to {
            let middle = (column as f32 + 0.5) * step - 0.5;
            let first = (middle - reach).ceil().max(0.0) as usize;
            let last = ((middle + reach).floor() as usize).min(width - 1);
            let (mut sum, mut whole) = ([0.0; PIXEL_BYTES], 0.0);
            for (index, pixel) in row.iter().enumerate().take(last + 1).skip(first) {
                let weight = 1.0 - (index as f32 - middle).abs() / reach;
                whole += weight;
                for (sum, channel) in sum.iter_mut().zip(pixel) {
                    *sum += channel * weight;
                }
            }
            made.push(sum.map(|sum| sum / whole));
        }
    }
    made
}

/// Rows of `width` pixels with every column as a row.
fn turned(pixels: &[Pixel], width: usize) -> Vec<Pixel> {
    let rows = pixels.len() / width;
    (0..width)
        .flat_map(|column| (0..rows).map(move |row| pixels[row * width + column]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_keep_their_shape_at_every_size() {
        for height in [24.0, 36.0, 64.0, 128.0, 256.0] {
            let logo = mark(MARK, height).expect("the mark");
            assert_eq!(logo.height as f32, height);
            // 180 x 128.
            assert!((logo.width as f32 - height * 180.0 / 128.0).abs() <= 0.5);
            assert_eq!(logo.pixels.len(), logo.width * logo.height * PIXEL_BYTES);
            // Nothing in its corner, the mark in it.
            assert!(logo.pixels[3] < 16);
            assert!(logo.pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 250));
        }
        let name = mark(NAME, 28.0).expect("the name");
        assert_eq!((name.width, name.height), (86, 28));
    }

    #[test]
    fn a_plain_colour_stays_the_same_when_it_is_resized() {
        let half = [[0.5; 4]; 12];
        for to in [1, 2, 3, 9] {
            let made = resized(&half, 4, to);
            assert_eq!(made.len(), 3 * to);
            let same = |pixel: &Pixel| pixel.iter().all(|c| (c - 0.5).abs() < 1e-5);
            assert!(made.iter().all(same));
        }
    }
}

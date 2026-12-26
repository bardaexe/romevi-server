// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The encoder's pictures, decoded by a decoder that is not ours.

use super::picture::*;
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// How far a decoded sample may be from what went in, on average, at a high quality.
const MEAN_TOLERANCE: f64 = 3.0;
/// How far any one decoded luma sample may be.
const SAMPLE_TOLERANCE: i32 = 24;
/// The quality the pictures are checked at.
const CHECKED_QUALITY: u32 = 90;

/// An NV12 picture of `width` by `height` whose luma and chroma `paint` gives for each place.
fn picture(width: usize, height: usize, paint: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let mut bytes = vec![0u8; width * height * 3 / 2];
    for y in 0..height {
        for x in 0..width {
            let [luma, blue, red] = paint(x, y);
            bytes[y * width + x] = luma;
            if x % 2 == 0 && y % 2 == 0 {
                let at = width * height + (y / 2) * width + x;
                bytes[at] = blue;
                bytes[at + 1] = red;
            }
        }
    }
    bytes
}

/// `jpeg` decoded, as luma, blue and red chroma for every pixel, with its size.
fn decoded(jpeg: &[u8]) -> (Vec<u8>, (usize, usize)) {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::YCbCr);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let pixels = decoder.decode().expect("a picture another decoder reads");
    (pixels, decoder.dimensions().unwrap())
}

/// The mean and the largest difference of the decoded luma against `nv12`'s.
fn luma_error(nv12: &[u8], pixels: &[u8], count: usize) -> (f64, i32) {
    let differences: Vec<i32> = (0..count)
        .map(|at| (i32::from(nv12[at]) - i32::from(pixels[at * 3])).abs())
        .collect();
    let mean = differences.iter().sum::<i32>() as f64 / count as f64;
    (mean, differences.into_iter().max().unwrap_or(0))
}

fn check(width: usize, height: usize, paint: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
    let nv12 = picture(width, height, &paint);
    let mut encoder = Encoder::new(width as u32, height as u32);
    let jpeg = encoder.encode(&nv12, CHECKED_QUALITY);
    let (pixels, size) = decoded(&jpeg);
    assert_eq!(size, (width, height));
    let (mean, most) = luma_error(&nv12, &pixels, width * height);
    assert!(mean < MEAN_TOLERANCE, "{width}x{height}: mean {mean}");
    assert!(most < SAMPLE_TOLERANCE, "{width}x{height}: most {most}");
    // The chroma of each pixel's 2x2 group, as it went in.
    let mut chroma_error = 0.0;
    for y in 0..height {
        for x in 0..width {
            let [_, blue, red] = paint(x & !1, y & !1);
            let at = (y * width + x) * 3;
            chroma_error += f64::from((i32::from(blue) - i32::from(pixels[at + 1])).abs());
            chroma_error += f64::from((i32::from(red) - i32::from(pixels[at + 2])).abs());
        }
    }
    let chroma_mean = chroma_error / (2 * width * height) as f64;
    assert!(
        chroma_mean < MEAN_TOLERANCE * 2.0,
        "chroma mean {chroma_mean}"
    );
    jpeg
}

#[test]
fn a_flat_grey_picture_decodes_to_itself() {
    check(64, 32, |_, _| [128, 128, 128]);
    check(32, 32, |_, _| [40, 128, 128]);
}

#[test]
fn a_gradient_in_colour_decodes_close_to_itself() {
    check(320, 180, |x, y| {
        [
            (x * 255 / 320) as u8,
            (y * 255 / 180) as u8,
            (255 - x * 255 / 320) as u8,
        ]
    });
}

#[test]
fn a_size_that_is_no_multiple_of_sixteen_repeats_its_edges() {
    check(454, 256, |x, y| {
        [(x * 255 / 454) as u8, 100, (y * 255 / 256) as u8]
    });
    check(2, 2, |_, _| [200, 90, 140]);
    check(18, 10, |x, _| [(x * 10) as u8, 128, 128]);
}

#[test]
fn a_lower_quality_gives_fewer_bytes() {
    let nv12 = picture(320, 180, |x, y| [((x * 7 + y * 13) % 256) as u8, 128, 128]);
    let mut encoder = Encoder::new(320, 180);
    let sizes: Vec<usize> = [70, 50, 30, 20]
        .into_iter()
        .map(|quality| encoder.encode(&nv12, quality).len())
        .collect();
    assert!(sizes.windows(2).all(|pair| pair[0] > pair[1]), "{sizes:?}");
}

#[test]
fn the_markers_come_in_order_and_the_scan_has_no_lone_ff() {
    let jpeg = check(48, 48, |x, y| [((x + y) * 2) as u8, 255, 0]);
    assert_eq!(&jpeg[..2], [MARKER, START_OF_IMAGE]);
    assert_eq!(&jpeg[jpeg.len() - 2..], [MARKER, END_OF_IMAGE]);
    // Walk the segments up to the scan: each marker and its length.
    let mut at = 2;
    let mut markers = Vec::new();
    while jpeg[at] == MARKER && markers.last() != Some(&START_OF_SCAN) {
        markers.push(jpeg[at + 1]);
        let length = usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
        at += 2 + length;
    }
    let expected = [
        APPLICATION_0,
        QUANTISATION_TABLES,
        QUANTISATION_TABLES,
        BASELINE_FRAME,
        HUFFMAN_TABLES,
        HUFFMAN_TABLES,
        HUFFMAN_TABLES,
        HUFFMAN_TABLES,
        START_OF_SCAN,
    ];
    assert_eq!(markers, expected);
    let scan = &jpeg[at..jpeg.len() - 2];
    for (index, byte) in scan.iter().enumerate() {
        if *byte == MARKER {
            assert_eq!(
                scan.get(index + 1),
                Some(&0),
                "an FF in the scan is stuffed"
            );
        }
    }
}

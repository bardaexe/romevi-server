// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One JPEG picture of a Motion JPEG stream, decoded: its size is checked from its header first
//! (no larger than [`MOST_SIDE`] either way, and the stream's own size when the stream says one),
//! then its pixels become rows of RGBx, four bytes a pixel, as the page's video takes them.

use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// The most pixels a picture may be either way: the H.264 path's limit.
pub const MOST_SIDE: u32 = 4096;
/// The bytes of a pixel: red, green, blue and one unused.
pub const BYTES_PER_PIXEL: usize = 4;

/// A picture decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Row after row, [`BYTES_PER_PIXEL`] a pixel, no padding.
    pub rows: Vec<u8>,
}

/// `bytes` (a whole JPEG picture) decoded; `stream` is the size the stream says its pictures are,
/// when it says one. Why not, when the picture is broken, too large or of another size.
pub fn decode(bytes: &[u8], stream: Option<(u32, u32)>) -> Result<Picture, String> {
    let most = MOST_SIDE as usize;
    let options = DecoderOptions::default()
        .set_max_width(most)
        .set_max_height(most)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder
        .decode_headers()
        .map_err(|error| format!("a broken picture: {error:?}"))?;
    let (width, height) = decoder.dimensions().ok_or("a picture with no size")?;
    let size = (
        u32::try_from(width).unwrap_or(u32::MAX),
        u32::try_from(height).unwrap_or(u32::MAX),
    );
    if size.0 > MOST_SIDE || size.1 > MOST_SIDE {
        return Err(format!("a picture of {}x{} is too large", size.0, size.1));
    }
    if let Some(stream) = stream.filter(|stream| *stream != size) {
        return Err(format!(
            "a picture of {}x{} in a stream of {}x{}",
            size.0, size.1, stream.0, stream.1
        ));
    }
    let rows = decoder
        .decode()
        .map_err(|error| format!("a broken picture: {error:?}"))?;
    if rows.len() != width * height * BYTES_PER_PIXEL {
        return Err("a picture that decoded to the wrong size".to_owned());
    }
    Ok(Picture {
        width: size.0,
        height: size.1,
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value every sample of the pictures made here decodes to: half the range (a DC
    /// coefficient of zero).
    const GREY: u8 = 128;

    /// A marker segment: the marker, its length, `body`.
    fn segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
        out.extend_from_slice(&[0xFF, marker]);
        out.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(body);
    }

    /// A grey baseline JPEG picture of `width` by `height`, written by hand from ITU-T T.81: one
    /// component, every divisor 1, a DC table and an AC table of one one-bit code each (category
    /// 0, end of block), so each block is the two bits `00`.
    fn grey(width: u16, height: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        segment(&mut out, 0xDB, &[[0u8].as_slice(), &[1; 64]].concat());
        let mut frame = vec![8];
        frame.extend_from_slice(&height.to_be_bytes());
        frame.extend_from_slice(&width.to_be_bytes());
        frame.extend_from_slice(&[1, 1, 0x11, 0]);
        segment(&mut out, 0xC0, &frame);
        for class in [0x00, 0x10] {
            let mut table = vec![class, 1];
            table.extend_from_slice(&[0; 15]);
            table.push(0);
            segment(&mut out, 0xC4, &table);
        }
        segment(&mut out, 0xDA, &[1, 1, 0x00, 0, 63, 0]);
        let blocks = usize::from(width).div_ceil(8) * usize::from(height).div_ceil(8);
        let bits = blocks * 2;
        out.extend(std::iter::repeat_n(0u8, bits / 8));
        if bits % 8 != 0 {
            // The last byte's unused bits are ones.
            out.push(0xFF >> (bits % 8));
        }
        out.extend_from_slice(&[0xFF, 0xD9]);
        out
    }

    #[test]
    fn a_picture_becomes_rows_of_rgbx() {
        let picture = decode(&grey(16, 8), None).unwrap();
        assert_eq!((picture.width, picture.height), (16, 8));
        assert_eq!(picture.rows.len(), 16 * 8 * BYTES_PER_PIXEL);
        for pixel in picture.rows.as_chunks::<BYTES_PER_PIXEL>().0 {
            assert_eq!(&pixel[..3], [GREY; 3]);
        }
        let odd = decode(&grey(10, 6), Some((10, 6))).unwrap();
        assert_eq!(odd.rows.len(), 10 * 6 * BYTES_PER_PIXEL);
    }

    #[test]
    fn a_picture_of_another_size_than_its_stream_or_too_large_is_refused() {
        assert!(decode(&grey(16, 8), Some((32, 8))).is_err());
        let too_large = u16::try_from(MOST_SIDE + 8).unwrap();
        assert!(decode(&grey(too_large, 8), None).is_err());
    }

    #[test]
    fn a_broken_picture_is_refused() {
        assert!(decode(b"not a picture", None).is_err());
        let whole = grey(16, 8);
        assert!(decode(&whole[..20], None).is_err());
    }
}

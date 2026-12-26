// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own JPEG encoder, written from the JPEG standard (ITU-T T.81, baseline sequential
//! with Huffman coding) and JFIF: an NV12 picture in, a whole JFIF picture out. Its chroma is
//! NV12's own, at half the size each way (4:2:0, so luma is sampled 2x2 in the frame header), in
//! JFIF's full range ([`crate::capture::screen::convert::Range::Full`]). The tables are Annex K's
//! ([`tables`]), the quantisation scaled by a quality.
//!
//! The picture is coded in units of 16x16 pixels: four luma blocks, then one of blue and one of
//! red chroma. A size that is no multiple of 16 repeats its last row and column.

mod dct;
mod entropy;
mod picture;
mod tables;

pub(crate) use picture::Encoder;

#[cfg(test)]
mod tests;

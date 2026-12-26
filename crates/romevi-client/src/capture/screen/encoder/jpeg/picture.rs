// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The encoder of one picture size ([`super`]): the headers, then every coding unit's blocks.

use super::dct::{self, Quantiser};
use super::entropy::{self, Bits, Codes, Tables};
use super::tables::{self, HuffmanSpec};

/// The markers of T.81 Table B.1: start and end of image, quantisation tables, a baseline frame,
/// Huffman tables, start of scan; and APP0, which JFIF's header is.
pub(super) const START_OF_IMAGE: u8 = 0xD8;
pub(super) const END_OF_IMAGE: u8 = 0xD9;
pub(super) const QUANTISATION_TABLES: u8 = 0xDB;
pub(super) const BASELINE_FRAME: u8 = 0xC0;
pub(super) const HUFFMAN_TABLES: u8 = 0xC4;
pub(super) const START_OF_SCAN: u8 = 0xDA;
pub(super) const APPLICATION_0: u8 = 0xE0;
/// The byte every marker starts with.
pub(super) const MARKER: u8 = 0xFF;
/// JFIF's APP0 body: its name, version 1.01, no density unit, a 1:1 pixel, no thumbnail.
const JFIF: [u8; 14] = [b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0];
/// A sample's precision, in bits.
const PRECISION: u8 = 8;
/// What is taken from every sample before its block is transformed (A.3.1): half the range.
const LEVEL_SHIFT: f32 = 128.0;
/// The pixels of a block's side, and of a coding unit's (2x2 luma blocks).
const BLOCK: usize = 8;
const UNIT: usize = 16;
/// The components: luma sampled 2x2 against the chroma's 1x1 (a byte, horizontal then vertical),
/// with the quantisation table and the Huffman tables each uses.
const LUMA_SAMPLING: u8 = 0x22;
const CHROMA_SAMPLING: u8 = 0x11;
/// The components' numbers: luma, blue chroma, red chroma.
const COMPONENTS: [u8; 3] = [1, 2, 3];
/// The quality whose tables are Annex K's as they are; a quality `q` divides them by `q / 50`.
const ANNEX_K_QUALITY: u32 = 50;
/// The best quality: every divisor 1 or near it.
const BEST_QUALITY: u32 = 100;
/// The spectral selection and approximation a baseline scan has: all 64 coefficients at once.
const WHOLE_SPECTRUM: [u8; 3] = [0, 63, 0];

/// A JPEG encoder for pictures of one size.
pub(crate) struct Encoder {
    width: usize,
    height: usize,
    quality: Option<u32>,
    luma_table: [u8; 64],
    chroma_table: [u8; 64],
    luma_quantiser: Quantiser,
    chroma_quantiser: Quantiser,
    codes: [Codes; 4],
}

impl Encoder {
    /// An encoder for `width` by `height` pictures (both even, as NV12 is).
    pub(crate) fn new(width: u32, height: u32) -> Self {
        Self {
            width: width as usize,
            height: height as usize,
            quality: None,
            luma_table: [1; 64],
            chroma_table: [1; 64],
            luma_quantiser: Quantiser::new(&[1; 64]),
            chroma_quantiser: Quantiser::new(&[1; 64]),
            codes: [
                Codes::new(&tables::LUMA_DC),
                Codes::new(&tables::LUMA_AC),
                Codes::new(&tables::CHROMA_DC),
                Codes::new(&tables::CHROMA_AC),
            ],
        }
    }

    /// `nv12` (a plane of luma, then interleaved blue and red chroma) as a JPEG picture at
    /// `quality` (1 to 100; higher is larger and better).
    pub(crate) fn encode(&mut self, nv12: &[u8], quality: u32) -> Vec<u8> {
        self.set_quality(quality);
        let mut out = Vec::with_capacity(self.width * self.height / 4);
        self.headers(&mut out);
        let mut bits = Bits::after(out);
        self.scan(&mut bits, nv12);
        let mut out = bits.finish();
        out.extend_from_slice(&[MARKER, END_OF_IMAGE]);
        out
    }

    /// The quantisation tables for `quality`, made only when it changes.
    fn set_quality(&mut self, quality: u32) {
        let quality = quality.clamp(1, BEST_QUALITY);
        if self.quality == Some(quality) {
            return;
        }
        self.luma_table = scaled(&tables::LUMA_QUANTISATION, quality);
        self.chroma_table = scaled(&tables::CHROMA_QUANTISATION, quality);
        self.luma_quantiser = Quantiser::new(&self.luma_table);
        self.chroma_quantiser = Quantiser::new(&self.chroma_table);
        self.quality = Some(quality);
    }

    /// SOI, JFIF's APP0, DQT, SOF0, DHT and SOS.
    fn headers(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&[MARKER, START_OF_IMAGE]);
        segment(out, APPLICATION_0, &JFIF);
        for (id, table) in [(0u8, &self.luma_table), (1, &self.chroma_table)] {
            let mut body = vec![id];
            body.extend(tables::ZIGZAG.iter().map(|index| table[*index]));
            segment(out, QUANTISATION_TABLES, &body);
        }
        let mut frame = vec![PRECISION];
        frame.extend_from_slice(&(self.height as u16).to_be_bytes());
        frame.extend_from_slice(&(self.width as u16).to_be_bytes());
        frame.push(COMPONENTS.len() as u8);
        let sampling = [
            (LUMA_SAMPLING, 0),
            (CHROMA_SAMPLING, 1),
            (CHROMA_SAMPLING, 1),
        ];
        for (component, (factors, table)) in COMPONENTS.iter().zip(sampling) {
            frame.extend_from_slice(&[*component, factors, table]);
        }
        segment(out, BASELINE_FRAME, &frame);
        // Each table's class (DC 0, AC 1) in the high four bits, its number in the low four.
        let huffman: [(u8, &HuffmanSpec); 4] = [
            (0x00, &tables::LUMA_DC),
            (0x10, &tables::LUMA_AC),
            (0x01, &tables::CHROMA_DC),
            (0x11, &tables::CHROMA_AC),
        ];
        for (id, spec) in huffman {
            let mut body = vec![id];
            body.extend_from_slice(&spec.counts);
            body.extend_from_slice(spec.values);
            segment(out, HUFFMAN_TABLES, &body);
        }
        let mut scan = vec![COMPONENTS.len() as u8];
        // Each component's DC table in the high four bits, its AC table in the low four.
        for (component, tables) in COMPONENTS.iter().zip([0x00, 0x11, 0x11]) {
            scan.extend_from_slice(&[*component, tables]);
        }
        scan.extend_from_slice(&WHOLE_SPECTRUM);
        segment(out, START_OF_SCAN, &scan);
    }

    /// Every coding unit, row after row.
    fn scan(&self, bits: &mut Bits, nv12: &[u8]) {
        let (luma, chroma) = nv12.split_at((self.width * self.height).min(nv12.len()));
        let luma_tables = Tables {
            dc: &self.codes[0],
            ac: &self.codes[1],
        };
        let chroma_tables = Tables {
            dc: &self.codes[2],
            ac: &self.codes[3],
        };
        let mut previous = [0i32; 3];
        let mut block = [0f32; 64];
        for top in (0..self.height).step_by(UNIT) {
            for left in (0..self.width).step_by(UNIT) {
                for (down, across) in [(0, 0), (0, BLOCK), (BLOCK, 0), (BLOCK, BLOCK)] {
                    self.luma_block(luma, (left + across, top + down), &mut block);
                    let zigzag = quantised(&mut block, &self.luma_quantiser);
                    entropy::block(bits, &luma_tables, &zigzag, &mut previous[0]);
                }
                for side in 0..2 {
                    self.chroma_block(chroma, (left / 2, top / 2), side, &mut block);
                    let zigzag = quantised(&mut block, &self.chroma_quantiser);
                    entropy::block(bits, &chroma_tables, &zigzag, &mut previous[1 + side]);
                }
            }
        }
    }

    /// The luma block whose top left is (`left`, `top`), level-shifted.
    fn luma_block(&self, luma: &[u8], (left, top): (usize, usize), block: &mut [f32; 64]) {
        for y in 0..BLOCK {
            let row = (top + y).min(self.height - 1) * self.width;
            for x in 0..BLOCK {
                let column = (left + x).min(self.width - 1);
                let sample = luma.get(row + column).copied().unwrap_or(0);
                block[y * BLOCK + x] = f32::from(sample) - LEVEL_SHIFT;
            }
        }
    }

    /// The chroma block (`side` 0 blue, 1 red) whose top left is (`left`, `top`) in chroma
    /// samples, level-shifted. A chroma row of NV12 is as many bytes as a luma row.
    fn chroma_block(
        &self,
        chroma: &[u8],
        (left, top): (usize, usize),
        side: usize,
        block: &mut [f32; 64],
    ) {
        let (columns, rows) = (self.width / 2, self.height / 2);
        for y in 0..BLOCK {
            let row = (top + y).min(rows.max(1) - 1) * self.width;
            for x in 0..BLOCK {
                let column = (left + x).min(columns.max(1) - 1);
                let sample = chroma.get(row + column * 2 + side).copied().unwrap_or(0);
                block[y * BLOCK + x] = f32::from(sample) - LEVEL_SHIFT;
            }
        }
    }
}

/// `block` transformed and quantised, its coefficients in zigzag order.
fn quantised(block: &mut [f32; 64], quantiser: &Quantiser) -> [i32; 64] {
    dct::forward(block);
    let mut zigzag = [0i32; 64];
    for (coefficient, index) in zigzag.iter_mut().zip(tables::ZIGZAG) {
        *coefficient = (block[index] * quantiser.multipliers[index]).round() as i32;
    }
    zigzag
}

/// An Annex K table for `quality`: each divisor times 50 / `quality`, rounded, 1 to 255.
fn scaled(table: &[u8; 64], quality: u32) -> [u8; 64] {
    table.map(|divisor| {
        let value = (u32::from(divisor) * ANNEX_K_QUALITY + quality / 2) / quality;
        value.clamp(1, u32::from(u8::MAX)) as u8
    })
}

/// A marker segment: the marker, its length (the two length bytes and `body`), `body`.
fn segment(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend_from_slice(&[MARKER, marker]);
    let length = (body.len() + 2) as u16;
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(body);
}

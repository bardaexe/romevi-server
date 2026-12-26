// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Baseline Huffman coding of the quantised blocks (T.81 F.1.2): the codes of a table (Annex C),
//! a block's DC difference and its AC coefficients as runs of zeros, and the bits written with a
//! zero byte after every `FF` the scan makes (B.1.1.5), so no marker is seen in it.

use super::tables::HuffmanSpec;

/// The AC value that says the rest of the block is zeros (end of block).
const END_OF_BLOCK: usize = 0x00;
/// The AC value for sixteen zeros in a row, when more come before the next coefficient.
const SIXTEEN_ZEROS: usize = 0xF0;
/// The longest run of zeros one AC value says before a coefficient.
const LONGEST_RUN: usize = 15;
/// The bits a run takes in an AC value, above its size category.
const RUN_SHIFT: usize = 4;
/// The byte a scan may not leave alone: a zero is written after it.
const MARKER_BYTE: u8 = 0xFF;
/// How many codes a table may hold: one per byte value.
const VALUES: usize = 256;

/// A table's codes, by value: the code and its length in bits (0: no code).
pub(super) struct Codes {
    code: [u16; VALUES],
    length: [u8; VALUES],
}

impl Codes {
    /// The codes of `spec`, as T.81 Annex C makes them: shortest first, each length's counting
    /// on from the last code of the length before, doubled.
    pub(super) fn new(spec: &HuffmanSpec) -> Self {
        let mut codes = Self {
            code: [0; VALUES],
            length: [0; VALUES],
        };
        let mut next = 0u16;
        let mut values = spec.values.iter();
        for (index, count) in spec.counts.iter().enumerate() {
            for value in values.by_ref().take(usize::from(*count)) {
                codes.code[usize::from(*value)] = next;
                codes.length[usize::from(*value)] = index as u8 + 1;
                next += 1;
            }
            next <<= 1;
        }
        codes
    }
}

/// The bits of a scan, written out as bytes.
pub(super) struct Bits {
    pub(super) out: Vec<u8>,
    /// Bits not yet written, the newest lowest.
    held: u64,
    count: u32,
}

impl Bits {
    /// Bits written after `out`.
    pub(super) fn after(out: Vec<u8>) -> Self {
        Self {
            out,
            held: 0,
            count: 0,
        }
    }

    /// The `length` lowest bits of `value`, highest first.
    fn put(&mut self, value: u32, length: u32) {
        self.held = (self.held << length) | u64::from(value);
        self.count += length;
        while self.count >= u8::BITS {
            self.count -= u8::BITS;
            let byte = (self.held >> self.count) as u8;
            self.out.push(byte);
            if byte == MARKER_BYTE {
                self.out.push(0);
            }
        }
        self.held &= (1u64 << self.count) - 1;
    }

    fn code(&mut self, codes: &Codes, value: usize) {
        self.put(u32::from(codes.code[value]), u32::from(codes.length[value]));
    }

    /// The scan ends: its last byte is filled with ones (F.1.2.3).
    pub(super) fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            let fill = u8::BITS - self.count;
            self.put((1 << fill) - 1, fill);
        }
        self.out
    }
}

/// A coefficient's size category (how many bits its magnitude takes) and its bits: the value
/// itself when positive, else one less than it, in that many bits (F.1.2.1).
fn category(value: i32) -> (u32, u32) {
    let size = u32::BITS - value.unsigned_abs().leading_zeros();
    let bits = if value < 0 { value - 1 } else { value } as u32;
    let mask = if size == 0 {
        0
    } else {
        u32::MAX >> (u32::BITS - size)
    };
    (size, bits & mask)
}

/// The tables a component's blocks are coded with.
pub(super) struct Tables<'a> {
    pub(super) dc: &'a Codes,
    pub(super) ac: &'a Codes,
}

/// One block's quantised coefficients, in zigzag order, after the component's last DC value
/// `previous` (which becomes this block's).
pub(super) fn block(bits: &mut Bits, tables: &Tables<'_>, zigzag: &[i32; 64], previous: &mut i32) {
    let (size, value) = category(zigzag[0] - *previous);
    *previous = zigzag[0];
    bits.code(tables.dc, size as usize);
    bits.put(value, size);
    let mut run = 0;
    for coefficient in &zigzag[1..] {
        if *coefficient == 0 {
            run += 1;
            continue;
        }
        while run > LONGEST_RUN {
            bits.code(tables.ac, SIXTEEN_ZEROS);
            run -= LONGEST_RUN + 1;
        }
        let (size, value) = category(*coefficient);
        bits.code(tables.ac, (run << RUN_SHIFT) | size as usize);
        bits.put(value, size);
        run = 0;
    }
    if run > 0 {
        bits.code(tables.ac, END_OF_BLOCK);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tables;
    use super::*;

    #[test]
    fn categories_are_the_standards() {
        assert_eq!(category(0), (0, 0));
        assert_eq!(category(1), (1, 1));
        assert_eq!(category(-1), (1, 0));
        assert_eq!(category(5), (3, 5));
        assert_eq!(category(-5), (3, 2));
        assert_eq!(category(-1023), (10, 0));
    }

    #[test]
    fn the_codes_of_table_k3_are_annex_cs() {
        let codes = Codes::new(&tables::LUMA_DC);
        // T.81 Table K.3: category 0 is 00, 1 is 010, 6 is 1110, 11 is 111111110.
        assert_eq!((codes.code[0], codes.length[0]), (0b00, 2));
        assert_eq!((codes.code[1], codes.length[1]), (0b010, 3));
        assert_eq!((codes.code[6], codes.length[6]), (0b1110, 4));
        assert_eq!((codes.code[11], codes.length[11]), (0b1_1111_1110, 9));
        for spec in [tables::LUMA_AC, tables::CHROMA_AC] {
            let total: usize = spec.counts.iter().map(|count| usize::from(*count)).sum();
            assert_eq!(total, spec.values.len());
        }
    }

    #[test]
    fn a_ff_byte_is_followed_by_a_zero_and_the_end_is_filled_with_ones() {
        let mut bits = Bits::after(Vec::new());
        bits.put(0xFF, 8);
        bits.put(0b101, 3);
        assert_eq!(bits.finish(), [0xFF, 0x00, 0b1011_1111]);
    }
}

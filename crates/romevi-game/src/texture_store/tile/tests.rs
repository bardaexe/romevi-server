// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from the tests of VODKA's `crates/larp-formats/src/texture.rs` (see `mod.rs`), cut to the
// thin 2D layouts kept here; the fixed vectors are new, worked out by hand from `MICRO`.

use super::*;

fn desc(width: u32, height: u32, mips: u32, element_bytes: u32, swizzle: Swizzle) -> Desc {
    let block = if element_bytes >= 8 { 4 } else { 1 };
    Desc {
        width: width * block,
        height: height * block,
        mips,
        element_bytes,
        block,
        swizzle,
    }
}

fn fill_pattern(buf: &mut [u8], seed: u64) {
    let mut x = seed ^ 0x9e37_79b9_7f4a_7c15;
    for chunk in buf.chunks_mut(8) {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        let bytes = x.wrapping_mul(0x2545_f491_4f6c_dd1d).to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
}

/// Detile every mip of a random texture, tile it back, and compare both with the address of
/// every element.
fn verify_layout(d: Desc, extra_row_pad: usize) {
    let layout = Layout::new(&d).expect("valid layout");
    let mut tiled = vec![0u8; layout.size as usize];
    fill_pattern(&mut tiled, 0x1234_5678);
    let bpe = d.element_bytes as usize;
    for mip in 0..d.mips {
        let m = &layout.mips[mip as usize];
        let row_bytes = m.width as usize * bpe;
        let row_pitch = (row_bytes + extra_row_pad).next_multiple_of(256);
        let mut linear = vec![0xAAu8; row_pitch * m.height as usize];
        layout.detile(&tiled, mip, &mut linear, row_pitch).unwrap();
        let mut retiled = vec![0x5Au8; layout.size as usize];
        layout.tile(&mut retiled, mip, &linear, row_pitch).unwrap();
        for y in 0..m.height {
            for x in 0..m.width {
                let off = layout.offset(mip, x, y).unwrap() as usize;
                let lin = y as usize * row_pitch + x as usize * bpe;
                assert_eq!(
                    &linear[lin..lin + bpe],
                    &tiled[off..off + bpe],
                    "detile {d:?} m={mip} ({x},{y})"
                );
                assert_eq!(
                    &retiled[off..off + bpe],
                    &tiled[off..off + bpe],
                    "tile {d:?} m={mip} ({x},{y})"
                );
            }
        }
    }
}

#[test]
fn tile_and_detile_match_the_address_of_every_element() {
    let shapes: &[(u32, u32, u32)] = &[
        (1, 1, 1),
        (3, 5, 1),
        (13, 7, 4),
        (65, 67, 7),
        (128, 128, 8),
        (260, 132, 5),
    ];
    for swizzle in [Swizzle::SW_4KB_S, Swizzle::SW_64KB_S] {
        for element_bytes in [4, 8, 16] {
            for &(width, height, mips) in shapes {
                verify_layout(desc(width, height, mips, element_bytes, swizzle), 0);
            }
            verify_layout(desc(197, 131, 4, element_bytes, swizzle), 512);
        }
    }
}

/// A texture whose every element holds its own index, tiled.
fn tiled_indexes(d: Desc) -> (Layout, Vec<u8>) {
    let layout = Layout::new(&d).unwrap();
    let m = layout.mips[0];
    let bpe = d.element_bytes as usize;
    let mut linear = vec![0u8; m.width as usize * m.height as usize * bpe];
    for (index, element) in linear.chunks_mut(bpe).enumerate() {
        element[..4].copy_from_slice(&(index as u32).to_le_bytes());
    }
    let mut tiled = vec![0u8; layout.size as usize];
    layout
        .tile(&mut tiled, 0, &linear, m.width as usize * bpe)
        .unwrap();
    (layout, tiled)
}

/// The index stored at byte `at` of the tiled texture.
fn index_at(tiled: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(tiled[at..at + 4].try_into().unwrap())
}

#[test]
fn a_64_kib_block_of_4_byte_texels_lies_as_its_pattern_says() {
    // x0 x1 y0 y1 y2 x2 on bits 2 to 7, then y3 x3 y4 x4 y5 x5 y6 x6: 128 x 128 a block.
    let (layout, tiled) = tiled_indexes(desc(256, 128, 1, 4, Swizzle::SW_64KB_S));
    assert_eq!(layout.block, [128, 128]);
    assert_eq!(layout.size, 2 * 65536);
    let width = 256;
    for (x, y, at) in [
        (1, 0, 4),
        (2, 0, 8),
        (0, 1, 16),
        (0, 4, 64),
        (4, 0, 128),
        (0, 8, 256),
        (8, 0, 512),
        (127, 127, 65532),
        (128, 0, 65536),
    ] {
        assert_eq!(index_at(&tiled, at), y * width + x, "({x}, {y})");
    }
}

#[test]
fn a_4_kib_block_of_bc1_blocks_lies_as_its_pattern_says() {
    // x0 y0 y1 x1 x2 on bits 3 to 7, then y2 x3 y3 x4: 32 x 16 blocks a 4 KiB block.
    let (layout, tiled) = tiled_indexes(desc(32, 32, 1, 8, Swizzle::SW_4KB_S));
    assert_eq!(layout.block, [32, 16]);
    assert_eq!(layout.size, 2 * 4096);
    let width = 32;
    for (x, y, at) in [
        (1, 0, 8),
        (0, 1, 16),
        (0, 2, 32),
        (2, 0, 64),
        (4, 0, 128),
        (0, 4, 256),
        (8, 0, 512),
        (0, 8, 1024),
        (16, 0, 2048),
        (31, 15, 4088),
        (0, 16, 4096),
    ] {
        assert_eq!(index_at(&tiled, at), y * width + x, "({x}, {y})");
    }
}

#[test]
fn a_64_kib_block_of_16_byte_blocks_lies_as_its_pattern_says() {
    // y0 y1 x0 x1 on bits 4 to 7, then y2 x2 y3 x3 y4 x4 y5 x5: 64 x 64 blocks.
    let (layout, tiled) = tiled_indexes(desc(64, 64, 1, 16, Swizzle::SW_64KB_S));
    assert_eq!(layout.block, [64, 64]);
    assert_eq!(layout.size, 65536);
    let width = 64;
    for (x, y, at) in [
        (0, 1, 16),
        (0, 2, 32),
        (1, 0, 64),
        (2, 0, 128),
        (0, 4, 256),
        (4, 0, 512),
    ] {
        assert_eq!(index_at(&tiled, at), y * width + x, "({x}, {y})");
    }
}

#[test]
fn mips_lie_smallest_first_after_the_tail() {
    // 512 x 512 RGBA8, nine levels on 64 KiB blocks: the tail takes the levels of 64 texels and
    // less, the larger ones follow it from the smallest up.
    let layout = Layout::new(&desc(512, 512, 10, 4, Swizzle::SW_64KB_S)).unwrap();
    assert_eq!(layout.first_tail_mip, 3);
    let offsets: Vec<u64> = layout.mips[..3].iter().map(|m| m.offset).collect();
    assert_eq!(offsets, [65536 + 65536 + 262144, 65536 + 65536, 65536]);
    assert_eq!(layout.size, 65536 + 65536 + 262144 + 1048576);
    assert_eq!(layout.bytes_from(1), 65536 + 65536 + 262144);
}

#[test]
fn a_short_buffer_is_refused() {
    let d = desc(64, 64, 1, 4, Swizzle::SW_4KB_S);
    let layout = Layout::new(&d).unwrap();
    let linear = vec![0u8; 64 * 64 * 4];
    let mut tiled = vec![0u8; layout.size as usize - 1];
    assert_eq!(
        layout.tile(&mut tiled, 0, &linear, 256),
        Err(Error::TooSmall)
    );
    assert_eq!(
        Layout::new(&Desc {
            swizzle: Swizzle(3),
            ..d
        }),
        Err(Error::Invalid)
    );
}

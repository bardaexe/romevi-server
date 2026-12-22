// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// Element bytes and block side of the formats the rows use.
fn element(format: u32) -> (u32, u32) {
    match format {
        28 | 87 => (4, 1),
        71 => (8, 4),
        77 | 98 | 99 => (16, 4),
        _ => panic!("no format {format} in these rows"),
    }
}

/// One row of the game's class table: the shape, then `a`/`b`/`n`, the page offsets and counts,
/// the pages in place, the total bytes and the 64 KiB blocks.
struct Row {
    size: (u32, u32),
    format: u32,
    sets: (u32, u32, u32),
    offsets: &'static [u32],
    counts: &'static [u32],
    in_place: u32,
    total: u64,
    blocks: u32,
}

const fn row(
    size: (u32, u32),
    format: u32,
    sets: (u32, u32, u32),
    offsets: &'static [u32],
    counts: &'static [u32],
    (in_place, total, blocks): (u32, u64, u32),
) -> Row {
    Row {
        size,
        format,
        sets,
        offsets,
        counts,
        in_place,
        total,
        blocks,
    }
}

/// The rows of the game's class table the design notes list (every family, every format).
const ROWS: [Row; 17] = [
    row((64, 64), 77, (1, 0, 1), &[0], &[1, 1], (0, 0x1000, 1)),
    row((256, 256), 77, (1, 0, 1), &[0], &[16, 16], (0, 0x10000, 1)),
    row((16, 16), 99, (3, 0, 1), &[0], &[1, 1], (0, 0x1000, 1)),
    row((32, 64), 71, (4, 0, 1), &[0], &[1, 1], (0, 0x1000, 1)),
    row(
        (256, 256),
        99,
        (1, 1, 2),
        &[0, 0],
        &[20, 4],
        (0, 0x14000, 2),
    ),
    row(
        (128, 128),
        87,
        (7, 1, 2),
        &[0, 0],
        &[22, 6],
        (0, 0x16000, 2),
    ),
    row((256, 128), 98, (5, 1, 2), &[0, 0], &[12, 4], (0, 0xC000, 1)),
    row(
        (1024, 128),
        71,
        (5, 1, 2),
        &[0, 0],
        &[24, 8],
        (0, 0x18000, 2),
    ),
    row((16, 256), 71, (2, 1, 2), &[0, 0], &[7, 3], (0, 0x7000, 1)),
    row((512, 512), 71, (0, 1, 0), &[0], &[32], (32, 0x20000, 2)),
    row((1024, 512), 98, (0, 1, 0), &[0], &[128], (128, 0x80000, 8)),
    row(
        (2048, 2048),
        98,
        (0, 1, 0),
        &[0],
        &[1024],
        (1024, 0x400000, 64),
    ),
    row(
        (512, 512),
        28,
        (5, 3, 0),
        &[96, 32, 16, 0],
        &[256, 64, 16, 16],
        (352, 0x160000, 22),
    ),
    row(
        (512, 2048),
        98,
        (5, 3, 0),
        &[112, 48, 16, 0],
        &[256, 64, 32, 16],
        (368, 0x170000, 23),
    ),
    row(
        (2048, 1024),
        71,
        (6, 3, 0),
        &[96, 32, 16, 0],
        &[256, 64, 16, 16],
        (352, 0x160000, 22),
    ),
    row(
        (4096, 4096),
        71,
        (8, 3, 0),
        &[688, 176, 48, 0],
        &[2048, 512, 128, 48],
        (2736, 0xAB0000, 171),
    ),
    row(
        (4096, 4096),
        98,
        (8, 3, 0),
        &[1376, 352, 96, 0],
        &[4096, 1024, 256, 96],
        (5472, 0x1560000, 342),
    ),
];

/// The family of a row's `a`/`b`/`n`.
fn family((a, b, n): (u32, u32, u32)) -> (Family, u32) {
    match (b, n) {
        (0, 1) => (Family::Small, a),
        (1, 2) => (Family::Pair, a + 1),
        (1, 0) => (Family::Single, 1),
        (3, 0) => (Family::Chain, a + 3),
        _ => panic!("no family has b = {b}, n = {n}"),
    }
}

fn padded(values: &[u32]) -> [u32; SETS] {
    let mut out = [0; SETS];
    out[..values.len()].copy_from_slice(values);
    out
}

#[test]
fn every_row_of_the_games_class_table_comes_out_the_same() {
    for row in &ROWS {
        let (family, levels) = family(row.sets);
        let (element_bytes, block) = element(row.format);
        let shape = Shape {
            width: row.size.0,
            height: row.size.1,
            format: row.format,
            element_bytes,
            block,
            levels,
            family,
        };
        let class = Class::new(&shape).unwrap_or_else(|why| panic!("{shape:?}: {why}"));
        let what = format!("{shape:?}");
        let (a, b, n) = row.sets;
        assert_eq!(class.key & 0x3FFF, u64::from(row.size.0 - 1), "{what}");
        assert_eq!(
            class.key >> 14 & 0x3FFF,
            u64::from(row.size.1 - 1),
            "{what}"
        );
        assert_eq!(class.key >> 28 & 0xF, u64::from(a), "{what}");
        assert_eq!(class.key >> 32 & 0x7, u64::from(b), "{what}");
        assert_eq!(class.key >> 35 & 0x7F, u64::from(row.format), "{what}");
        assert_eq!(class.key >> 42 & 0x7FF, 0, "{what}: depth 1");
        assert_eq!(class.key >> 53 & 0x3, 1, "{what}: 2D");
        assert_eq!(class.key >> 56 & 0x7, u64::from(n), "{what}");
        assert_eq!(class.offsets, padded(row.offsets), "{what}");
        // The Small rows list one offset and two counts: both sets are the whole texture.
        assert_eq!(class.counts, padded(row.counts), "{what}");
        assert_eq!(class.in_place, row.in_place, "{what}");
        assert_eq!(class.total, row.total, "{what}");
        assert_eq!(class.blocks, row.blocks, "{what}");
    }
}

#[test]
fn a_shape_past_its_familys_limit_is_refused() {
    let shape = |width, height, levels, family| Shape {
        width,
        height,
        format: 71,
        element_bytes: 8,
        block: 4,
        levels,
        family,
    };
    // 512 x 512 BC1 is 128 KiB: past Small and Pair.
    assert_eq!(
        Class::new(&shape(512, 512, 1, Family::Small)),
        Err(ClassProblem::Family)
    );
    assert_eq!(
        Class::new(&shape(512, 512, 8, Family::Pair)),
        Err(ClassProblem::Family)
    );
    // 4096 x 4096 BC1 is 8 MiB: past Single.
    assert_eq!(
        Class::new(&shape(4096, 4096, 1, Family::Single)),
        Err(ClassProblem::Family)
    );
    // A chain of 64 x 64 has its third level in the tail.
    assert_eq!(
        Class::new(&shape(64, 64, 5, Family::Chain)),
        Err(ClassProblem::Family)
    );
    // A Single texture has one level, a Pair two at least.
    assert_eq!(
        Class::new(&shape(64, 64, 2, Family::Single)),
        Err(ClassProblem::Family)
    );
    assert_eq!(
        Class::new(&shape(64, 64, 1, Family::Pair)),
        Err(ClassProblem::Family)
    );
    assert_eq!(
        Class::new(&shape(0, 64, 1, Family::Small)),
        Err(ClassProblem::Layout)
    );
}

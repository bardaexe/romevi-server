// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A texture's class in the game's store format: the 64-bit key the store's entry carries (the
//! game builds the class record from it, function `0x51FB680` of build 1.0.2.1), and the page
//! offsets and counts that record holds, from the texture's tiled layout. Only the four families
//! the game itself uses for flat textures are written (`docs/design/GAME-TEXTURES.md`).

use super::tile::{Desc, Layout, Swizzle};

/// Bytes of a store page: textures and their level sets are placed in these.
pub const PAGE: u64 = 4096;
/// Bytes of a 64 KiB block: a class counts its size in them.
pub const BLOCK: u64 = 64 * 1024;

/// The largest whole texture of the Small family, as the game's classes of it have.
pub const SMALL_MAX: u64 = 64 * 1024;
/// The most levels a Small texture has among the game's classes.
pub const SMALL_MAX_LEVELS: u32 = 8;
/// The largest whole texture of the Pair family, as the game's classes of it have.
pub const PAIR_MAX: u64 = 96 * 1024;
/// The most levels a Pair texture has among the game's classes.
pub const PAIR_MAX_LEVELS: u32 = 10;
/// The largest Single texture: one level of 2048 x 2048 BC7.
pub const SINGLE_MAX: u64 = 4 * 1024 * 1024;
/// Levels of a Chain texture that load one by one above its tail.
pub const CHAIN_STREAMED: u32 = 3;

// The class key's fields (code 0x51FB680, checked against every class of the game's table).
/// Bits 0 to 13: width - 1.
const WIDTH_SHIFT: u32 = 0;
/// Bits 14 to 27: height - 1.
const HEIGHT_SHIFT: u32 = 14;
/// Bits 28 to 31: `a`, the levels of the set that is always loaded.
const TAIL_LEVELS_SHIFT: u32 = 28;
/// Bits 32 to 34: `b`, the levels above it that load one by one.
const STREAMED_LEVELS_SHIFT: u32 = 32;
/// Bits 35 to 41: the DXGI format number.
const FORMAT_SHIFT: u32 = 35;
/// Bits 53 to 54: the dimension.
const DIMENSION_SHIFT: u32 = 53;
/// The dimension field of a flat texture.
const DIMENSION_2D: u64 = 1;
/// Bits 56 to 58: `n`, how many level sets reload whole.
const WHOLE_SETS_SHIFT: u32 = 56;
/// The largest side the 14-bit fields hold.
const MAX_SIDE: u32 = 1 << 14;
/// The largest `a` (4 bits), `b` and `n` (3 bits), and format (7 bits).
const MAX_TAIL_LEVELS: u32 = 15;
const MAX_FORMAT: u32 = 127;
/// Level sets a class record has room for.
pub const SETS: usize = 4;

/// The four shapes of class the game uses for flat textures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// The whole texture loads at once: up to 64 KiB, 1 to 8 levels, 4 KiB blocks.
    Small,
    /// The largest level loads on its own: up to 96 KiB, 2 to 10 levels, 4 KiB blocks.
    Pair,
    /// One level: up to 4 MiB, 64 KiB blocks.
    Single,
    /// Three levels load one by one above the tail: 64 KiB blocks, the third level not in the tail.
    Chain,
}

impl Family {
    /// `a`, `b` and `n` of the class key for `levels` levels.
    fn sets(self, levels: u32) -> (u32, u32, u32) {
        match self {
            Family::Small => (levels, 0, 1),
            Family::Pair => (levels - 1, 1, 2),
            Family::Single => (0, 1, 0),
            Family::Chain => (levels - CHAIN_STREAMED, CHAIN_STREAMED, 0),
        }
    }

    /// The swizzle mode the family's classes use.
    fn swizzle(self) -> Swizzle {
        match self {
            Family::Small | Family::Pair => Swizzle::SW_4KB_S,
            Family::Single | Family::Chain => Swizzle::SW_64KB_S,
        }
    }
}

/// A texture to place: its size in texels, its format, its levels and its family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub width: u32,
    pub height: u32,
    /// The DXGI format number.
    pub format: u32,
    /// Bytes of an element: a texel, or a 4 x 4 block of a compressed format.
    pub element_bytes: u32,
    /// Texels per element side: 1, or 4 for a compressed format.
    pub block: u32,
    pub levels: u32,
    pub family: Family,
}

/// Why a shape makes no class of its family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClassProblem {
    #[error("the console layout cannot hold this texture")]
    Layout,
    #[error("the texture does not fit its family once laid out for the console")]
    Family,
}

/// A class and the layout of a texture of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Class {
    /// The key the store's entry carries.
    pub key: u64,
    /// The tiled layout: [`Layout::size`] bytes are the texture in the store.
    pub layout: Layout,
    /// Pages from the texture's first page to each level set.
    pub offsets: [u32; SETS],
    /// Pages each level set takes.
    pub counts: [u32; SETS],
    /// Pages kept in place (all of them for 64 KiB blocks, none for 4 KiB blocks).
    pub in_place: u32,
    /// Bytes of the whole texture, a multiple of [`PAGE`].
    pub total: u64,
    /// 64 KiB blocks the texture takes.
    pub blocks: u32,
}

impl Class {
    /// The class of `shape`, refused when its tiled layout breaks its family's limits.
    pub fn new(shape: &Shape) -> Result<Class, ClassProblem> {
        let family = shape.family;
        let swizzle = family.swizzle();
        let layout = Layout::new(&Desc {
            width: shape.width,
            height: shape.height,
            mips: shape.levels,
            element_bytes: shape.element_bytes,
            block: shape.block,
            swizzle,
        })
        .map_err(|_| ClassProblem::Layout)?;
        if !fits(shape, &layout) {
            return Err(ClassProblem::Family);
        }
        let (tail, streamed, whole) = family.sets(shape.levels);
        let key = key(shape, tail, streamed, whole);
        let (offsets, counts) = if swizzle == Swizzle::SW_4KB_S {
            nested_sets(&layout, streamed)
        } else {
            ranged_sets(&layout, tail, streamed)
        };
        let total = layout.size;
        let in_place = if swizzle == Swizzle::SW_4KB_S {
            0
        } else {
            pages(total)
        };
        Ok(Class {
            key,
            offsets,
            counts,
            in_place,
            total,
            blocks: u32::try_from(total.div_ceil(BLOCK)).unwrap_or(u32::MAX),
            layout,
        })
    }
}

/// Whether the tiled texture keeps to its family's limits.
fn fits(shape: &Shape, layout: &Layout) -> bool {
    let sides = (1..=MAX_SIDE).contains(&shape.width) && (1..=MAX_SIDE).contains(&shape.height);
    let fields = shape.format <= MAX_FORMAT && sides;
    let levels = shape.levels;
    fields
        && match shape.family {
            Family::Small => levels <= SMALL_MAX_LEVELS && layout.size <= SMALL_MAX,
            Family::Pair => (2..=PAIR_MAX_LEVELS).contains(&levels) && layout.size <= PAIR_MAX,
            Family::Single => levels == 1 && layout.size <= SINGLE_MAX,
            Family::Chain => {
                levels > CHAIN_STREAMED
                    && levels - CHAIN_STREAMED <= MAX_TAIL_LEVELS
                    && layout.first_tail_mip >= CHAIN_STREAMED
            }
        }
}

/// The class key of `shape` with these level sets.
fn key(shape: &Shape, tail: u32, streamed: u32, whole: u32) -> u64 {
    u64::from(shape.width - 1) << WIDTH_SHIFT
        | u64::from(shape.height - 1) << HEIGHT_SHIFT
        | u64::from(tail) << TAIL_LEVELS_SHIFT
        | u64::from(streamed) << STREAMED_LEVELS_SHIFT
        | u64::from(shape.format) << FORMAT_SHIFT
        | DIMENSION_2D << DIMENSION_SHIFT
        | u64::from(whole) << WHOLE_SETS_SHIFT
}

/// Pages of `bytes`, rounded up.
fn pages(bytes: u64) -> u32 {
    u32::try_from(bytes.div_ceil(PAGE)).unwrap_or(u32::MAX)
}

/// 4 KiB blocks: the sets are nested and start at the texture's start, the whole chain first,
/// then the chain from level `streamed` (the smaller levels lie first).
fn nested_sets(layout: &Layout, streamed: u32) -> ([u32; SETS], [u32; SETS]) {
    let mut counts = [0; SETS];
    counts[0] = pages(layout.size);
    counts[1] = pages(layout.bytes_from(streamed));
    ([0; SETS], counts)
}

/// 64 KiB blocks: each level above the tail has its own range, and the tail set (the chain from
/// level `streamed`) is at the start.
fn ranged_sets(layout: &Layout, tail: u32, streamed: u32) -> ([u32; SETS], [u32; SETS]) {
    let (mut offsets, mut counts) = ([0; SETS], [0; SETS]);
    let element_bytes = u64::from(layout.desc.element_bytes);
    for (set, mip) in layout.mips.iter().take(streamed as usize).enumerate() {
        offsets[set] = pages(mip.offset);
        counts[set] = pages(u64::from(mip.pitch) * u64::from(mip.rows) * element_bytes);
    }
    if tail > 0 {
        counts[streamed as usize] = pages(layout.bytes_from(streamed));
    }
    (offsets, counts)
}

#[cfg(test)]
#[path = "class_tests.rs"]
mod tests;

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The rules a streamed texture (`.dds`) passes, the same on the server and in every game: the
//! header, the formats, the sizes and the mip levels, and which of the game's four texture
//! shapes (a [`Family`]) it takes. A DDS file is plain image data: the checks stop a renamed or
//! damaged file and a texture the game could not hold; they say which sizes work when one is
//! refused.
//!
//! The four families are the shapes the game's own texture stores use for most of their
//! textures (the texture stores guide lists them): a small texture held whole, a small chain
//! held in two sets, one large level, and a large chain whose three largest levels load one by
//! one. Sizes below are the image data's own (each level in whole 4 x 4 blocks).

/// `DDS ` as a little-endian word: the first four bytes of every DDS file.
pub const DDS_MAGIC: u32 = 0x2053_4444;
/// The magic and the 124-byte header.
pub const HEADER_LEN: usize = 128;
/// The extended header that follows when the pixel format's code is `DX10`.
pub const DX10_LEN: usize = 20;
/// The header's own size field.
const HEADER_SIZE: u32 = 124;
/// Where the header's fields are, from the file's start.
const AT_HEIGHT: usize = 12;
const AT_WIDTH: usize = 16;
const AT_DEPTH: usize = 24;
const AT_MIPS: usize = 28;
const AT_FOUR_CC: usize = 84;
const AT_CAPS2: usize = 112;
/// Where the extended header's fields are.
const AT_DXGI: usize = HEADER_LEN;
const AT_DIMENSION: usize = HEADER_LEN + 4;
const AT_MISC: usize = HEADER_LEN + 8;
const AT_ARRAY: usize = HEADER_LEN + 12;
/// The pixel format codes taken.
const FOUR_CC_DX10: u32 = u32::from_le_bytes(*b"DX10");
const LEGACY: [(u32, u32); 6] = [
    (u32::from_le_bytes(*b"DXT1"), BC1),
    (u32::from_le_bytes(*b"DXT5"), BC3),
    (u32::from_le_bytes(*b"ATI1"), BC4),
    (u32::from_le_bytes(*b"BC4U"), BC4),
    (u32::from_le_bytes(*b"ATI2"), BC5),
    (u32::from_le_bytes(*b"BC5U"), BC5),
];
/// The header's cube map and volume bits (`caps2`), and the extended header's cube bit.
const CAPS2_CUBE: u32 = 0x200;
const CAPS2_VOLUME: u32 = 0x20_0000;
const MISC_CUBE: u32 = 0x4;
/// The extended header's dimension of a 2D texture.
const DIMENSION_2D: u32 = 3;

/// DXGI format numbers.
const RGBA8: u32 = 28;
const RGBA8_SRGB: u32 = 29;
const BC1: u32 = 71;
const BC1_SRGB: u32 = 72;
const BC3: u32 = 77;
const BC3_SRGB: u32 = 78;
const BC4: u32 = 80;
const BC5: u32 = 83;
const BGRA8: u32 = 87;
const BGRA8_SRGB: u32 = 91;
const BC6H: u32 = 95;
const BC7: u32 = 98;
const BC7_SRGB: u32 = 99;

/// The smallest and largest width or height.
pub const MIN_SIDE: u32 = 4;
pub const MAX_SIDE: u32 = 4096;
/// Bytes in a KiB.
const KIB: u64 = 1024;
/// The most a [`Family::Small`] texture may hold, and its most levels.
pub const SMALL_MAX: u64 = 64 * KIB;
const SMALL_MAX_LEVELS: u32 = 8;
/// The most a [`Family::Pair`] texture may hold, and its most levels.
pub const PAIR_MAX: u64 = 96 * KIB;
const PAIR_MAX_LEVELS: u32 = 10;
/// The most a [`Family::Single`] texture's one level may hold.
pub const SINGLE_MAX: u64 = 4 * KIB * KIB;
/// The least the third level of a [`Family::Chain`] texture holds.
pub const CHAIN_THIRD_MIN: u64 = 64 * KIB;
/// The levels a [`Family::Chain`] texture loads one by one: the three largest.
pub const CHAIN_STREAMED: u32 = 3;
/// The game lays [`Family::Small`] and [`Family::Pair`] textures out in blocks of 4 KiB, and
/// [`Family::Single`] and [`Family::Chain`] textures in blocks of 64 KiB (the swizzle modes of the
/// game's own classes of those families).
pub const SMALL_BLOCK: u64 = 4 * KIB;
pub const LARGE_BLOCK: u64 = 64 * KIB;
/// The levels one shared block of the layout holds are its size's power of two less this.
const SHARED_LEVELS_BELOW: u32 = 4;

/// A pixel format a streamed texture may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// Its DXGI number.
    pub dxgi: u32,
    /// Bytes of one element: a texel, or a 4 x 4 block of a compressed format.
    pub element_bytes: u32,
    /// Texels along an element's side: 1, or 4 for block compression.
    pub block: u32,
    /// Its name for people.
    pub name: &'static str,
}

/// Every format taken.
pub const FORMATS: [Format; 13] = [
    format(RGBA8, 4, 1, "RGBA8"),
    format(RGBA8_SRGB, 4, 1, "RGBA8 (sRGB)"),
    format(BC1, 8, 4, "BC1"),
    format(BC1_SRGB, 8, 4, "BC1 (sRGB)"),
    format(BC3, 16, 4, "BC3"),
    format(BC3_SRGB, 16, 4, "BC3 (sRGB)"),
    format(BC4, 8, 4, "BC4"),
    format(BC5, 16, 4, "BC5"),
    format(BGRA8, 4, 1, "BGRA8"),
    format(BGRA8_SRGB, 4, 1, "BGRA8 (sRGB)"),
    format(BC6H, 16, 4, "BC6H"),
    format(BC7, 16, 4, "BC7"),
    format(BC7_SRGB, 16, 4, "BC7 (sRGB)"),
];

const fn format(dxgi: u32, element_bytes: u32, block: u32, name: &'static str) -> Format {
    Format {
        dxgi,
        element_bytes,
        block,
        name,
    }
}

/// The format of DXGI number `dxgi`, if it is taken.
pub fn format_of(dxgi: u32) -> Option<Format> {
    FORMATS.into_iter().find(|known| known.dxgi == dxgi)
}

/// The shape the game holds a texture in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Family {
    /// Held whole: up to 64 KiB, one to eight levels.
    Small,
    /// A chain up to 96 KiB, held as its largest level and the rest.
    Pair,
    /// One level above 64 KiB, up to 4 MiB.
    Single,
    /// A chain whose third level holds at least 64 KiB: its three largest levels load one by one.
    Chain,
}

impl Family {
    /// The family's word in logs and the `asset check` table.
    pub fn word(self) -> &'static str {
        match self {
            Family::Small => "small",
            Family::Pair => "pair",
            Family::Single => "single",
            Family::Chain => "chain",
        }
    }
}

/// What a streamed texture is, once it passed every rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dds {
    pub width: u32,
    pub height: u32,
    pub format: Format,
    /// The levels the file holds.
    pub stored_levels: u32,
    /// The levels the game is given: the stored ones, the chain cut where a side reaches 4.
    pub levels: u32,
    /// Where the largest level's data starts in the file.
    pub data: usize,
    pub family: Family,
}

/// Why a `.dds` file is refused, in words for whoever made it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DdsProblem {
    #[error("it is not a DDS file (it must start with `DDS ` and a 124-byte header)")]
    Magic,
    #[error("it is shorter than its DDS header")]
    Short,
    #[error(
        "its pixel format is not one a texture may have; save it as BC1, BC3, BC4, BC5, \
         BC6H, BC7, RGBA8 or BGRA8"
    )]
    Format,
    #[error("it is a cube map, an array or a volume texture; only flat (2D) textures are taken")]
    NotFlat,
    #[error("it is {0} x {1}; a texture's width and height are powers of two from 4 to 4096")]
    Size(u32, u32),
    #[error("it has {0} mip levels; save it with one level or with the whole chain of mip levels")]
    Levels(u32),
    #[error("its header says {declared} bytes, the file has {actual}")]
    Length { declared: u64, actual: u64 },
    #[error("the game cannot hold a {width} x {height} {format} texture {levels}; {advice}")]
    Shape {
        width: u32,
        height: u32,
        format: &'static str,
        levels: &'static str,
        advice: String,
    },
}

/// The little-endian word at `at`, if the bytes hold it.
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(four.try_into().ok()?))
}

/// Read and check a whole `.dds` file: its header, its format, its sizes, its levels, its
/// length, and the family it takes.
pub fn check(bytes: &[u8]) -> Result<Dds, DdsProblem> {
    let (width, height, format, stored_levels, data) = read_header(bytes)?;
    if !side(width) || !side(height) {
        return Err(DdsProblem::Size(width, height));
    }
    let levels = given_levels(width, height, stored_levels)?;
    let declared = data as u64 + chain_bytes(width, height, format, stored_levels);
    if declared != bytes.len() as u64 {
        return Err(DdsProblem::Length {
            declared,
            actual: bytes.len() as u64,
        });
    }
    let family = family(width, height, format, levels)?;
    Ok(Dds {
        width,
        height,
        format,
        stored_levels,
        levels,
        data,
        family,
    })
}

/// The header's width, height, format, stored levels and where the data starts.
fn read_header(bytes: &[u8]) -> Result<(u32, u32, Format, u32, usize), DdsProblem> {
    if word(bytes, 0) != Some(DDS_MAGIC) || word(bytes, 4).is_some_and(|size| size != HEADER_SIZE) {
        return Err(DdsProblem::Magic);
    }
    let field = |at| word(bytes, at).ok_or(DdsProblem::Short);
    let (height, width, depth) = (field(AT_HEIGHT)?, field(AT_WIDTH)?, field(AT_DEPTH)?);
    let levels = field(AT_MIPS)?.max(1);
    let caps2 = field(AT_CAPS2)?;
    if caps2 & (CAPS2_CUBE | CAPS2_VOLUME) != 0 || depth > 1 {
        return Err(DdsProblem::NotFlat);
    }
    let four_cc = field(AT_FOUR_CC)?;
    if four_cc != FOUR_CC_DX10 {
        let (_, dxgi) = LEGACY
            .into_iter()
            .find(|(code, _)| *code == four_cc)
            .ok_or(DdsProblem::Format)?;
        let format = format_of(dxgi).ok_or(DdsProblem::Format)?;
        return Ok((width, height, format, levels, HEADER_LEN));
    }
    let format = format_of(field(AT_DXGI)?).ok_or(DdsProblem::Format)?;
    let flat = field(AT_DIMENSION)? == DIMENSION_2D
        && field(AT_MISC)? & MISC_CUBE == 0
        && field(AT_ARRAY)? <= 1;
    if !flat {
        return Err(DdsProblem::NotFlat);
    }
    Ok((width, height, format, levels, HEADER_LEN + DX10_LEN))
}

/// A width or height a texture may have.
fn side(texels: u32) -> bool {
    texels.is_power_of_two() && (MIN_SIDE..=MAX_SIDE).contains(&texels)
}

/// The levels of a whole chain down to where the smaller side is 4 texels.
pub fn chain_to_four(width: u32, height: u32) -> u32 {
    width.min(height).max(MIN_SIDE).ilog2() - MIN_SIDE.ilog2() + 1
}

/// The levels of a whole chain down to 1 x 1.
fn chain_to_one(width: u32, height: u32) -> u32 {
    width.max(height).max(1).ilog2() + 1
}

/// The levels the game is given of a file that stores `stored`: one, or the chain cut where
/// the smaller side reaches 4 (a file whose chain goes on to 1 x 1 is cut there too).
fn given_levels(width: u32, height: u32, stored: u32) -> Result<u32, DdsProblem> {
    let four = chain_to_four(width, height);
    if stored == 1 {
        Ok(1)
    } else if stored == four || stored == chain_to_one(width, height) {
        Ok(four)
    } else {
        Err(DdsProblem::Levels(stored))
    }
}

/// Bytes of level `level` of a `width` x `height` texture: whole elements in both directions.
pub fn level_bytes(width: u32, height: u32, format: Format, level: u32) -> u64 {
    let along = |texels: u32| u64::from((texels >> level).max(1).div_ceil(format.block));
    along(width) * along(height) * u64::from(format.element_bytes)
}

/// Bytes of the first `levels` levels.
pub fn chain_bytes(width: u32, height: u32, format: Format, levels: u32) -> u64 {
    (0..levels)
        .map(|level| level_bytes(width, height, format, level))
        .sum()
}

/// The family a texture of these sizes takes, or why none does (with the nearest that fits).
pub fn family(width: u32, height: u32, format: Format, levels: u32) -> Result<Family, DdsProblem> {
    fits(width, height, format, levels).ok_or_else(|| DdsProblem::Shape {
        width,
        height,
        format: format.name,
        levels: if levels == 1 {
            "without mip levels"
        } else {
            "with mip levels"
        },
        advice: advice(width, height, format, levels),
    })
}

/// The most bytes the first `levels` levels take in the game's console layout, laid out in
/// blocks of `block` bytes (2 to the power of an even or odd number of elements on a side).
///
/// The layout pads each level to whole blocks on both sides and puts the small levels at the
/// end of the chain together in one block. This pads both sides to the block's longer side and
/// starts that shared block only where a level is at most half the block's shorter side on both
/// sides, so it is never less than the layout itself: a texture held by a limit in these bytes
/// is held by it in the game too. For square textures it is the layout's own size.
pub fn laid_out_bytes(width: u32, height: u32, format: Format, levels: u32, block: u64) -> u64 {
    let element_bytes = u64::from(format.element_bytes);
    let elements_log2 = (block / element_bytes).ilog2();
    let long_side = 1u64 << elements_log2.div_ceil(2);
    let short_side = 1u64 << (elements_log2 / 2);
    // The most levels one shared block holds: the layout's limit for blocks of 4 KiB and up.
    let most_shared = block.ilog2().saturating_sub(SHARED_LEVELS_BELOW);
    let along =
        |texels: u32, level: u32| u64::from((texels >> level).max(1).div_ceil(format.block));
    let mut bytes = 0;
    for level in 0..levels {
        let (across, down) = (along(width, level), along(height, level));
        let small = across <= short_side / 2 && down <= short_side / 2;
        if levels > 1 && small && levels - level <= most_shared {
            return bytes + block;
        }
        bytes +=
            across.next_multiple_of(long_side) * down.next_multiple_of(long_side) * element_bytes;
    }
    bytes
}

/// The family that holds the texture, if one does. The limits are on the bytes the texture takes
/// in the game's layout (a very narrow texture takes more than its pixels); the least a
/// [`Family::Chain`] texture's third level holds is on its plain bytes, which the layout never
/// makes less.
fn fits(width: u32, height: u32, format: Format, levels: u32) -> Option<Family> {
    let small_blocks = laid_out_bytes(width, height, format, levels, SMALL_BLOCK);
    if small_blocks <= SMALL_MAX && levels <= SMALL_MAX_LEVELS {
        return Some(Family::Small);
    }
    if levels > 1 && small_blocks <= PAIR_MAX && levels <= PAIR_MAX_LEVELS {
        return Some(Family::Pair);
    }
    if levels == 1 {
        let large_blocks = laid_out_bytes(width, height, format, levels, LARGE_BLOCK);
        return (large_blocks <= SINGLE_MAX).then_some(Family::Single);
    }
    let third = level_bytes(width, height, format, CHAIN_STREAMED - 1);
    (levels > CHAIN_STREAMED && third >= CHAIN_THIRD_MIN).then_some(Family::Chain)
}

/// What to do instead: the same texture without or with mip levels, then in a smaller format.
fn advice(width: u32, height: u32, format: Format, levels: u32) -> String {
    let chain = chain_to_four(width, height);
    let other = if levels == 1 { chain } else { 1 };
    let kind = if other == 1 {
        "without mip levels"
    } else {
        "with mip levels"
    };
    if fits(width, height, format, other).is_some() {
        return format!("save it {kind}");
    }
    for smaller in [BC7, BC1] {
        let smaller = format_of(smaller).unwrap_or(format);
        for tried in [levels.min(chain), other] {
            if smaller.dxgi != format.dxgi && fits(width, height, smaller, tried).is_some() {
                let how = if tried == 1 {
                    "without mip levels"
                } else {
                    "with mip levels"
                };
                return format!("save it as {} {how}", smaller.name);
            }
        }
    }
    "make it smaller: up to 2048 x 2048 without mip levels, or a chain whose third level \
     holds at least 64 KiB"
        .to_owned()
}

#[cfg(test)]
#[path = "dds_tests.rs"]
mod tests;

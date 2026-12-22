// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// How a test file names its format.
#[derive(Clone, Copy)]
enum Code {
    Legacy(&'static [u8; 4]),
    Dx10(u32),
}

/// A DDS file of these sizes, its data zeroed, `extra` bytes longer (or shorter) than it should.
fn file(width: u32, height: u32, code: Code, levels: u32, extra: isize) -> Vec<u8> {
    let mut bytes = vec![0u8; HEADER_LEN];
    let put = |bytes: &mut Vec<u8>, at: usize, value: u32| {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    };
    put(&mut bytes, 0, DDS_MAGIC);
    put(&mut bytes, 4, 124);
    put(&mut bytes, AT_HEIGHT, height);
    put(&mut bytes, AT_WIDTH, width);
    put(&mut bytes, AT_MIPS, levels);
    let dxgi = match code {
        Code::Legacy(four_cc) => {
            put(&mut bytes, AT_FOUR_CC, u32::from_le_bytes(*four_cc));
            LEGACY
                .into_iter()
                .find(|(code, _)| *code == u32::from_le_bytes(*four_cc))
                .map_or(BC1, |(_, dxgi)| dxgi)
        }
        Code::Dx10(dxgi) => {
            put(&mut bytes, AT_FOUR_CC, FOUR_CC_DX10);
            bytes.resize(HEADER_LEN + DX10_LEN, 0);
            put(&mut bytes, AT_DXGI, dxgi);
            put(&mut bytes, AT_DIMENSION, DIMENSION_2D);
            put(&mut bytes, AT_ARRAY, 1);
            dxgi
        }
    };
    let format = format_of(dxgi).unwrap_or(FORMATS[0]);
    let data = chain_bytes(width, height, format, levels.max(1)) as isize;
    let length = bytes.len() as isize + data + extra;
    bytes.resize(length as usize, 0);
    bytes
}

#[test]
fn every_format_code_reads_legacy_and_extended() {
    for (code, dxgi) in [
        (b"DXT1", BC1),
        (b"DXT5", BC3),
        (b"ATI1", BC4),
        (b"BC4U", BC4),
        (b"ATI2", BC5),
        (b"BC5U", BC5),
    ] {
        let dds = check(&file(64, 64, Code::Legacy(code), 1, 0)).unwrap();
        assert_eq!(dds.format.dxgi, dxgi);
        assert_eq!(dds.data, HEADER_LEN);
    }
    for format in FORMATS {
        let dds = check(&file(64, 64, Code::Dx10(format.dxgi), 1, 0)).unwrap();
        assert_eq!(dds.format, format);
        assert_eq!(dds.data, HEADER_LEN + DX10_LEN);
    }
    assert_eq!(
        check(&file(64, 64, Code::Legacy(b"DXT3"), 1, 0)),
        Err(DdsProblem::Format)
    );
    assert_eq!(
        check(&file(64, 64, Code::Dx10(2), 1, 0)),
        Err(DdsProblem::Format)
    );
}

#[test]
fn a_truncated_padded_or_foreign_file_is_refused() {
    let short = file(64, 64, Code::Legacy(b"DXT5"), 1, -1);
    assert!(matches!(check(&short), Err(DdsProblem::Length { .. })));
    let padded = file(64, 64, Code::Legacy(b"DXT5"), 1, 1);
    assert!(matches!(check(&padded), Err(DdsProblem::Length { .. })));
    assert_eq!(check(b"RSC8...."), Err(DdsProblem::Magic));
    assert_eq!(check(&padded[..40]), Err(DdsProblem::Short));
}

#[test]
fn cubes_arrays_and_volumes_are_refused() {
    let mut cube = file(64, 64, Code::Legacy(b"DXT1"), 1, 0);
    cube[AT_CAPS2..AT_CAPS2 + 4].copy_from_slice(&CAPS2_CUBE.to_le_bytes());
    assert_eq!(check(&cube), Err(DdsProblem::NotFlat));
    let mut volume = file(64, 64, Code::Legacy(b"DXT1"), 1, 0);
    volume[AT_DEPTH..AT_DEPTH + 4].copy_from_slice(&4u32.to_le_bytes());
    assert_eq!(check(&volume), Err(DdsProblem::NotFlat));
    let mut array = file(64, 64, Code::Dx10(BC7), 1, 0);
    array[AT_ARRAY..AT_ARRAY + 4].copy_from_slice(&6u32.to_le_bytes());
    assert_eq!(check(&array), Err(DdsProblem::NotFlat));
    let mut extended_cube = file(64, 64, Code::Dx10(BC7), 1, 0);
    extended_cube[AT_MISC..AT_MISC + 4].copy_from_slice(&MISC_CUBE.to_le_bytes());
    assert_eq!(check(&extended_cube), Err(DdsProblem::NotFlat));
}

#[test]
fn sides_are_powers_of_two_from_four_to_4096() {
    for (width, height) in [(100, 64), (2, 64), (8192, 64), (64, 48)] {
        assert_eq!(
            check(&file(width, height, Code::Dx10(BC7), 1, 0)),
            Err(DdsProblem::Size(width, height))
        );
    }
    assert!(check(&file(4, 4096, Code::Legacy(b"DXT1"), 1, 0)).is_ok());
}

#[test]
fn levels_are_one_or_the_whole_chain_cut_at_four() {
    assert_eq!(chain_to_four(512, 512), 8);
    assert_eq!(chain_to_four(2048, 1024), 9);
    assert_eq!(chain_to_four(16, 256), 3);
    let to_four = check(&file(256, 256, Code::Dx10(BC1), 7, 0)).unwrap();
    assert_eq!((to_four.stored_levels, to_four.levels), (7, 7));
    let to_one = check(&file(512, 512, Code::Dx10(BGRA8), 10, 0)).unwrap();
    assert_eq!((to_one.stored_levels, to_one.levels), (10, 8));
    assert_eq!(
        check(&file(256, 256, Code::Dx10(BC1), 4, 0)),
        Err(DdsProblem::Levels(4))
    );
}

/// The family of a file, or the refusal's words.
fn family_of(width: u32, height: u32, dxgi: u32, levels: u32) -> Result<Family, String> {
    let levels = if levels == 1 {
        1
    } else {
        chain_to_four(width, height)
    };
    check(&file(width, height, Code::Dx10(dxgi), levels, 0))
        .map(|dds| dds.family)
        .map_err(|why| why.to_string())
}

#[test]
fn each_family_holds_up_to_its_edge() {
    // 64 KiB: one level of 256 x 256 BC3 is exactly that.
    assert_eq!(family_of(256, 256, BC3, 1), Ok(Family::Small));
    assert_eq!(family_of(512, 256, BC3, 1), Ok(Family::Single));
    assert_eq!(family_of(256, 256, BC1, 0), Ok(Family::Small));
    // Up to 96 KiB with a chain: 256 x 256 BC3 holds 85 KiB.
    assert_eq!(family_of(256, 256, BC3, 0), Ok(Family::Pair));
    assert_eq!(family_of(128, 128, BGRA8, 0), Ok(Family::Pair));
    // 4 MiB in one level: 2048 x 2048 BC7.
    assert_eq!(family_of(2048, 2048, BC7, 1), Ok(Family::Single));
    assert!(family_of(4096, 2048, BC7, 1).is_err());
    // A chain whose third level holds 64 KiB: 1024 x 1024 BC7, 512 x 512 RGBA8.
    assert_eq!(family_of(1024, 1024, BC7, 0), Ok(Family::Chain));
    assert_eq!(family_of(512, 512, RGBA8, 0), Ok(Family::Chain));
    assert_eq!(family_of(4096, 4096, BC1, 0), Ok(Family::Chain));
    assert!(family_of(512, 512, BC7, 0).is_err());
}

#[test]
fn a_refusal_names_what_fits_instead() {
    let chain_too_small = family_of(512, 512, BC7, 0).unwrap_err();
    assert!(chain_too_small.contains("512 x 512 BC7 texture with mip levels"));
    assert!(chain_too_small.ends_with("save it without mip levels"));
    let level_too_large = family_of(4096, 2048, BC7, 1).unwrap_err();
    assert!(level_too_large.ends_with("save it with mip levels"));
    let uncompressed = family_of(2048, 2048, RGBA8, 1).unwrap_err();
    assert!(uncompressed.ends_with("save it with mip levels"));
    let wide = family_of(4096, 64, BC1, 0).unwrap_err();
    assert!(wide.contains("save it"), "{wide}");
}

#[test]
fn the_layout_bound_is_the_plain_size_of_square_textures_and_more_for_narrow_ones() {
    let format = |dxgi| format_of(dxgi).unwrap();
    // 128 x 128 RGBA8 without levels: 64 KiB, as its pixels.
    assert_eq!(
        laid_out_bytes(128, 128, format(RGBA8), 1, SMALL_BLOCK),
        64 * KIB
    );
    // 256 x 256 BC7 to 4 x 4: 64, 16 and 4 KiB, then one shared block for the four smallest.
    assert_eq!(
        laid_out_bytes(256, 256, format(BC7), 7, SMALL_BLOCK),
        88 * KIB
    );
    // 4 x 1024 RGBA8: 16 KiB of pixels, but each row is padded to 32 texels.
    assert_eq!(
        laid_out_bytes(4, 1024, format(RGBA8), 1, SMALL_BLOCK),
        128 * KIB
    );
    assert_eq!(family_of(4, 1024, RGBA8, 1), Ok(Family::Single));
    // 8 x 1024 RGBA8 with its two levels: 40 KiB of pixels, 192 KiB laid out.
    assert!(family_of(8, 1024, RGBA8, 0).is_err());
}

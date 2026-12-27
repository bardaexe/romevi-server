// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A movie as the game's player loads it. The player takes only a `GFX` file whose first tag is
//! `ExporterInfo`, the tag its own export tool writes; other tools write neither. So a movie that
//! passed [`super::check()`] gets both here, and everything else in it stays as it is.

/// The signature of a file the player loads.
const SIGNATURE: &[u8; 3] = b"GFX";
/// Where the file's length is in the header, and where the header's fixed part ends.
const LENGTH: std::ops::Range<usize> = 4..8;
/// The bits of the stage rectangle that say how wide its four values are.
const FIELD_SIZE_BITS: usize = 5;
/// The stage rectangle's values.
const FIELDS: usize = 4;
/// The frame rate and the frame count, after the rectangle.
const RATE_AND_COUNT: usize = 4;
/// The bits of a tag's code and length word that hold the length.
const LENGTH_BITS: u32 = 6;
/// `ExporterInfo`'s code.
const EXPORTER_INFO: u16 = 1000;
/// `ExporterInfo` as a version 4.4 export writes it, with nothing special in it: the version,
/// no flags (u32), images kept as they are (14), an empty prefix, an empty name, and no code
/// offsets (u16).
const EXPORTED: [u8; 12] = [0x04, 0x04, 0, 0, 0, 0, 14, 0, 0, 0, 0, 0];

/// `bytes`, a movie that passed the check, as the game's player loads it. `None` for bytes that
/// end inside the header.
pub fn as_loaded(bytes: &[u8]) -> Option<Vec<u8>> {
    let first_tag = first_tag(bytes)?;
    let mut out = bytes.to_vec();
    out[..SIGNATURE.len()].copy_from_slice(SIGNATURE);
    let word = bytes.get(first_tag..first_tag + 2)?;
    if u16::from_le_bytes([word[0], word[1]]) >> LENGTH_BITS != EXPORTER_INFO {
        let head = (EXPORTER_INFO << LENGTH_BITS) | EXPORTED.len() as u16;
        let tag = head.to_le_bytes().into_iter().chain(EXPORTED);
        out.splice(first_tag..first_tag, tag);
        let length = u32::try_from(out.len()).ok()?;
        out[LENGTH].copy_from_slice(&length.to_le_bytes());
    }
    Some(out)
}

/// Where the movie's first tag is: after the header, the stage's rectangle, the frame rate and
/// the frame count.
fn first_tag(bytes: &[u8]) -> Option<usize> {
    let width = usize::from(bytes.get(LENGTH.end)? >> (u8::BITS as usize - FIELD_SIZE_BITS));
    let stage = (FIELD_SIZE_BITS + FIELDS * width).div_ceil(u8::BITS as usize);
    Some(LENGTH.end + stage + RATE_AND_COUNT)
}

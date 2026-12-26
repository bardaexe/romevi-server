// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The samples of a Motion JPEG recording: each one a whole JPEG picture (ITU-T T.81, B.2.1: it
//! starts with the marker SOI and ends with EOI). The server checks every fragment of such a
//! recording before it keeps it ([`jpeg_samples`]); what is inside a picture is the player's
//! decoder's to read.

use super::fragment::SAMPLE_SIZES;
use super::kinds;
use super::read::{boxes, child, trun_column};

/// The marker a JPEG picture starts with (start of image, T.81 Table B.1).
const START_OF_IMAGE: [u8; 2] = [0xFF, 0xD8];
/// The marker it ends with (end of image).
const END_OF_IMAGE: [u8; 2] = [0xFF, 0xD9];

/// Whether `bytes` are a whole JPEG picture, as far as its first and last markers say.
pub(super) fn whole(bytes: &[u8]) -> bool {
    bytes.len() >= START_OF_IMAGE.len() + END_OF_IMAGE.len()
        && bytes.starts_with(&START_OF_IMAGE)
        && bytes.ends_with(&END_OF_IMAGE)
}

/// Whether every fragment in `part` (a `moof` and its `mdat`, after the header when it is the
/// first part) holds whole JPEG pictures: its `trun`'s sizes add up to its `mdat` exactly, and
/// each sample is a whole picture. False for a part of other boxes.
pub fn jpeg_samples(part: &[u8]) -> bool {
    let Some(found) = boxes(part) else {
        return false;
    };
    let fragments = match &found[..] {
        [(kinds::FTYP, _), (kinds::MOOV, _), after @ ..] => after,
        all => all,
    };
    fragments.chunks(2).all(|pair| match pair {
        [(kinds::MOOF, moof), (kinds::MDAT, data)] => pictures(moof, data),
        _ => false,
    })
}

/// Whether the samples the `moof` body `moof` lists are whole pictures in the `mdat` body
/// `data`, and fill it.
fn pictures(moof: &[u8], data: &[u8]) -> bool {
    let sizes = child(moof, kinds::TRAF)
        .and_then(|traf| child(traf, kinds::TRUN))
        .and_then(|trun| trun_column(trun, SAMPLE_SIZES));
    let Some(sizes) = sizes else {
        return false;
    };
    let mut rest = data;
    for size in sizes {
        let Ok(size) = usize::try_from(size) else {
            return false;
        };
        let Some(picture) = rest.get(..size) else {
            return false;
        };
        if !whole(picture) {
            return false;
        }
        rest = &rest[size..];
    }
    rest.is_empty()
}

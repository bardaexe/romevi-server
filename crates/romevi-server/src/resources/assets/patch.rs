// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `asset patch`: a copy of one of the game's metadata files (`.zmt`) with some of its scalar
//! values changed in place, its structure untouched. An edit names a byte offset, a type and a
//! value (`0x1A4:f32=1.25`); the offsets come from comparing two of the game's own files. The
//! game resource's 16-byte header is never changed, and the source file never is.

use romevi_session::assets::header::{HEADER_LEN, Rsc8};
use std::path::Path;

/// The most edits one run makes.
pub const MAX_EDITS: usize = 256;

/// One scalar to write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    pub offset: u64,
    pub value: Scalar,
}

/// A value of one of the types the game's metadata keeps, little-endian.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scalar {
    U8(u8),
    U16(u16),
    U32(u32),
    I32(i32),
    U64(u64),
    F32(f32),
}

impl Scalar {
    fn bytes(self) -> Vec<u8> {
        match self {
            Scalar::U8(value) => vec![value],
            Scalar::U16(value) => value.to_le_bytes().to_vec(),
            Scalar::U32(value) => value.to_le_bytes().to_vec(),
            Scalar::I32(value) => value.to_le_bytes().to_vec(),
            Scalar::U64(value) => value.to_le_bytes().to_vec(),
            Scalar::F32(value) => value.to_le_bytes().to_vec(),
        }
    }
}

/// An offset in decimal or `0x` hex.
fn offset(text: &str) -> Result<u64, String> {
    let parsed = match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => text.parse(),
    };
    parsed.map_err(|_| format!("`{text}` is not an offset (decimal, or hex as 0x1A4)"))
}

/// One `--set` argument: `<offset>:<type>=<value>`, types `u8`, `u16`, `u32`, `i32`, `u64`,
/// `f32`.
pub fn parse_edit(text: &str) -> Result<Edit, String> {
    let (place, value) = text
        .split_once('=')
        .ok_or_else(|| format!("`{text}` is not <offset>:<type>=<value>"))?;
    let (at, kind) = place
        .split_once(':')
        .ok_or_else(|| format!("`{text}` is not <offset>:<type>=<value>"))?;
    let bad = |_| format!("`{value}` is not a {kind}");
    let value = match kind {
        "u8" => Scalar::U8(value.parse().map_err(bad)?),
        "u16" => Scalar::U16(value.parse().map_err(bad)?),
        "u32" => Scalar::U32(value.parse().map_err(bad)?),
        "i32" => Scalar::I32(value.parse().map_err(bad)?),
        "u64" => Scalar::U64(value.parse().map_err(bad)?),
        "f32" => {
            let number: f32 = value
                .parse()
                .map_err(|_| format!("`{value}` is not a f32"))?;
            if !number.is_finite() {
                return Err(format!("`{value}` is not a finite number"));
            }
            Scalar::F32(number)
        }
        other => {
            return Err(format!(
                "`{other}` is not a type: u8, u16, u32, i32, u64 or f32"
            ));
        }
    };
    Ok(Edit {
        offset: offset(at)?,
        value,
    })
}

/// `bytes` with `edits` written: each inside the file and past its header; what each
/// replaced, as a line for people.
pub fn apply(bytes: &mut [u8], edits: &[Edit]) -> Result<Vec<String>, String> {
    if edits.is_empty() || edits.len() > MAX_EDITS {
        return Err(format!("give 1 to {MAX_EDITS} edits"));
    }
    Rsc8::read(bytes).map_err(|why| format!("the source is not a game resource: {why}"))?;
    let mut said = Vec::new();
    for edit in edits {
        let written = edit.value.bytes();
        let start = usize::try_from(edit.offset).map_err(|_| "offset too large".to_owned())?;
        let end = start
            .checked_add(written.len())
            .filter(|&end| end <= bytes.len())
            .ok_or_else(|| format!("offset {:#x} is past the file's end", edit.offset))?;
        if start < HEADER_LEN {
            return Err(format!(
                "offset {:#x} is inside the 16-byte header, which stays as it is",
                edit.offset
            ));
        }
        let before = hex(&bytes[start..end]);
        bytes[start..end].copy_from_slice(&written);
        said.push(format!("{:#x}: {before} -> {}", edit.offset, hex(&written)));
    }
    Ok(said)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Read `source`, apply `edits`, write `out` (a new file, never the source): the lines `apply`
/// gives.
pub fn patch_file(source: &Path, out: &Path, edits: &[Edit]) -> Result<Vec<String>, String> {
    if out.exists() {
        return Err(format!(
            "{} exists; give a new file to write",
            out.display()
        ));
    }
    let mut bytes =
        std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?;
    let said = apply(&mut bytes, edits)?;
    std::fs::write(out, &bytes).map_err(|error| format!("{}: {error}", out.display()))?;
    Ok(said)
}

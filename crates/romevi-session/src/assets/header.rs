// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The header checks a file passes on the server and again in every game before the game sees
//! it. They stop accidents and cheap attacks (a renamed file of another kind, a truncated or
//! padded file, a section the game's decoder would misread); they cannot make a hostile file
//! safe, since the game parses what is inside.
//!
//! A game resource starts with 16 bytes: the magic `RSC8`, a version word, and the sizes of its
//! system and graphics sections (sizes in the high bits, flags in the low four; the system
//! word's top bit is a flag too). The file is exactly the header and both sections, and a
//! section above 64 KiB is a whole number of 64 KiB blocks: the game's decoder (RVA
//! `0x04EFCAA0`) reads a larger section as whole blocks plus a tail, and a loose file with a
//! tail crashed the game.

use super::dds::{Dds, DdsProblem};
use super::limits::MAX_TEXT_DATA;

/// `RSC8` as a little-endian word: the first four bytes of every game resource.
pub const RSC8_MAGIC: u32 = 0x3843_5352;
/// The header's length in bytes.
pub const HEADER_LEN: usize = 16;
/// The block a large section is counted in.
pub const SECTION_BLOCK: u64 = 0x1_0000;
/// The system size word's size bits (the top bit and the low four are flags).
const SYSTEM_SIZE_MASK: u32 = 0x7FFF_FFF0;
/// The graphics size word's size bits (the low four are flags).
const GRAPHICS_SIZE_MASK: u32 = 0xFFFF_FFF0;
/// The version word's format generation: its second byte.
const GENERATION_SHIFT: u32 = 8;
/// One byte.
const BYTE_MASK: u32 = 0xFF;
/// The start of a UTF-8 file's byte order mark, which a text data file may begin with.
const UTF8_BOM: &str = "\u{feff}";

/// The format generations the game's own files of an extension use, from what the files a
/// project wrote for this build carry (a texture dictionary at `0x1F03`, props and archetypes
/// at `0x1F..`). An extension that is not listed has not been surveyed: its files are kept and
/// served, and never given to the game until it is.
pub const GENERATIONS: [(&str, &[u8]); 3] = [("ztd", &[0x1F]), ("zdr", &[0x1F]), ("ztyp", &[0x1F])];

/// Why a file's header is refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HeaderProblem {
    #[error("it is shorter than a game resource's 16-byte header")]
    Short,
    #[error("it does not start with `RSC8`; it is not a game resource file")]
    Magic,
    #[error("its format version {0:#06x} is not one the game's own files of this kind use")]
    Version(u32),
    #[error("its header says {declared} bytes, the file has {actual}")]
    Length { declared: u64, actual: u64 },
    #[error(
        "its {0} section is larger than 64 KiB but not a whole number of 64 KiB blocks; pad it"
    )]
    Unpadded(&'static str),
    #[error("it is not UTF-8 text")]
    NotText,
    #[error("it is larger than the 4 MiB a text data file may be")]
    TextTooLarge,
    #[error("it does not look like XML (it must start with `<`)")]
    NotXml,
    #[error("{0}")]
    Texture(#[from] DdsProblem),
}

/// What a resource header says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rsc8 {
    pub version: u32,
    pub system: u64,
    pub graphics: u64,
}

impl Rsc8 {
    /// Read the first [`HEADER_LEN`] bytes of a file.
    pub fn read(header: &[u8]) -> Result<Self, HeaderProblem> {
        let word = |at: usize| -> Result<u32, HeaderProblem> {
            let bytes = header.get(at..at + 4).ok_or(HeaderProblem::Short)?;
            Ok(u32::from_le_bytes(
                bytes.try_into().map_err(|_| HeaderProblem::Short)?,
            ))
        };
        if word(0)? != RSC8_MAGIC {
            return Err(HeaderProblem::Magic);
        }
        Ok(Self {
            version: word(4)?,
            system: u64::from(word(8)? & SYSTEM_SIZE_MASK),
            graphics: u64::from(word(12)? & GRAPHICS_SIZE_MASK),
        })
    }

    /// The format generation: the version word's second byte.
    pub fn generation(&self) -> u8 {
        u8::try_from((self.version >> GENERATION_SHIFT) & BYTE_MASK).unwrap_or(u8::MAX)
    }
}

/// The generations surveyed for `extension`, if it was.
pub fn generations(extension: &str) -> Option<&'static [u8]> {
    GENERATIONS
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(extension))
        .map(|(_, generations)| *generations)
}

/// Check a game resource file of `extension` from its first bytes and its length. An extension
/// not surveyed yet passes the generation check (it is never registered, [`generations`]).
pub fn check_resource(extension: &str, header: &[u8], length: u64) -> Result<Rsc8, HeaderProblem> {
    let rsc8 = Rsc8::read(header)?;
    if let Some(known) = generations(extension)
        && !known.contains(&rsc8.generation())
    {
        return Err(HeaderProblem::Version(rsc8.version));
    }
    let declared = (HEADER_LEN as u64) + rsc8.system + rsc8.graphics;
    if declared != length {
        return Err(HeaderProblem::Length {
            declared,
            actual: length,
        });
    }
    for (name, size) in [("system", rsc8.system), ("graphics", rsc8.graphics)] {
        if size > SECTION_BLOCK && size % SECTION_BLOCK != 0 {
            return Err(HeaderProblem::Unpadded(name));
        }
    }
    Ok(rsc8)
}

/// Check a text data file (`.meta`, `.xml`): UTF-8, at most [`MAX_TEXT_DATA`], no NUL, and XML
/// at first sight. Its structure is the game's to read; the strict parse is the server's and
/// the framework's (they hold an XML reader, this crate does not).
pub fn check_text(bytes: &[u8]) -> Result<&str, HeaderProblem> {
    if bytes.len() as u64 > MAX_TEXT_DATA {
        return Err(HeaderProblem::TextTooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| HeaderProblem::NotText)?;
    if text.contains('\0') {
        return Err(HeaderProblem::NotText);
    }
    if !text
        .strip_prefix(UTF8_BOM)
        .unwrap_or(text)
        .trim_start()
        .starts_with('<')
    {
        return Err(HeaderProblem::NotXml);
    }
    Ok(text)
}

/// Check a streamed texture (`.dds`), read whole: the rules of [`super::dds`].
pub fn check_texture(bytes: &[u8]) -> Result<Dds, HeaderProblem> {
    Ok(super::dds::check(bytes)?)
}

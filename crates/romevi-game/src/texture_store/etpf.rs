// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Writing a texture store in the game's `ETPF` format, as plain (not compressed) bytes:
//!
//! | Offset | What |
//! |---|---|
//! | 0 | `ETPF` |
//! | 4 | The byte the game's own stores have, then the flags (bit 1 set), then two zero bytes |
//! | 8 | The count (`u32`) |
//! | 12 | Bytes the loader skips after the keys (`u32`): 0 |
//! | 16 | Count entries: the class key (`u64`), then the first page (`u64`, bits 0 to 20) |
//! | then | Count texture keys (`u64`), in the entries' order |
//! | pages | Each texture's tiled bytes at its page |
//!
//! Every texture starts on a 64 KiB boundary and the file ends on one, so a texture's level sets
//! never share a block with another texture's (the game's own stores pack them by 4 KiB pages;
//! the wider spacing only costs disk).

use super::class::{BLOCK, PAGE};

/// `ETPF`, the store's first four bytes.
pub const MAGIC: [u8; 4] = *b"ETPF";
/// Byte 4 of the game's own stores (store 52 of build 1.0.2.1). The loader does not test it.
const VERSION: u8 = 0x7A;
/// Byte 5: the flags. Bit 1 must be set (the loader, `0x3BDD340`, refuses the store without it).
const FLAGS: u8 = 0x02;
/// Bytes of the header before the entries.
const HEADER: usize = 16;
/// Bytes of one entry: the class key and the first page.
const ENTRY: usize = 16;
/// Bytes of one texture key.
const KEY: usize = 8;
/// The most textures a store of ours holds: the game's index keeps a texture's place in a store
/// in 15 bits.
pub const MAX_TEXTURES: usize = 32_767;
/// The first page is kept in bits 0 to 20 of the entry's second word.
const MAX_PAGE: u64 = (1 << 21) - 1;

/// One texture of a store: the key the game finds it by, its class key, and its tiled bytes
/// (the class's total).
#[derive(Clone, Copy, Debug)]
pub struct Texture<'a> {
    pub key: u64,
    pub class: u64,
    pub bytes: &'a [u8],
}

/// Why a store was not written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EtpfProblem {
    #[error("a store holds at most {MAX_TEXTURES} textures, not {0}")]
    TooMany(usize),
    #[error("a store holds no texture")]
    Empty,
    #[error("two textures of a store have the key {0:#018x}")]
    Twice(u64),
    #[error("the store would be larger than 8 GiB")]
    TooLarge,
}

/// Pages of `bytes` rounded up to whole 64 KiB blocks.
fn block_pages(bytes: u64) -> u64 {
    bytes.div_ceil(BLOCK) * (BLOCK / PAGE)
}

/// The store of `textures`, ordered by key (the loader sorts them anyway).
pub fn write(textures: &[Texture<'_>]) -> Result<Vec<u8>, EtpfProblem> {
    if textures.len() > MAX_TEXTURES {
        return Err(EtpfProblem::TooMany(textures.len()));
    }
    if textures.is_empty() {
        return Err(EtpfProblem::Empty);
    }
    let mut sorted: Vec<&Texture<'_>> = textures.iter().collect();
    sorted.sort_by_key(|texture| texture.key);
    if let Some(pair) = sorted.windows(2).find(|pair| pair[0].key == pair[1].key) {
        return Err(EtpfProblem::Twice(pair[0].key));
    }
    let table = HEADER + sorted.len() * (ENTRY + KEY);
    let mut page = block_pages(table as u64);
    let mut pages = Vec::with_capacity(sorted.len());
    for texture in &sorted {
        pages.push(page);
        page += block_pages(texture.bytes.len() as u64);
    }
    if pages.last().is_some_and(|&last| last > MAX_PAGE) {
        return Err(EtpfProblem::TooLarge);
    }
    let mut out =
        Vec::with_capacity(usize::try_from(page * PAGE).map_err(|_| EtpfProblem::TooLarge)?);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&[VERSION, FLAGS, 0, 0]);
    out.extend_from_slice(&(sorted.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for (texture, first) in sorted.iter().zip(&pages) {
        out.extend_from_slice(&texture.class.to_le_bytes());
        out.extend_from_slice(&first.to_le_bytes());
    }
    for texture in &sorted {
        out.extend_from_slice(&texture.key.to_le_bytes());
    }
    for (texture, first) in sorted.iter().zip(&pages) {
        out.resize((first * PAGE) as usize, 0);
        out.extend_from_slice(texture.bytes);
    }
    out.resize((page * PAGE) as usize, 0);
    Ok(out)
}

#[cfg(test)]
#[path = "etpf_tests.rs"]
mod tests;

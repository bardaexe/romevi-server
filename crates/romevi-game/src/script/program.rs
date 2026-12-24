// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's loaded script programs: finding one's code, and how it is held.
//!
//! The game's script store keeps its programs by slot. A program's name hash gives its slot through
//! the store's hash map (`{u32 hash, u32 slot, u32 next}` entries, the same lookup
//! `DOES_SCRIPT_WITH_NAME_HASH_EXIST` makes), and the slot its entry in the store's pool
//! ([`POOL_STRIDE`] bytes each, the program first). The program keeps its name hash and a pointer
//! to its code, which is held as the program file has it: each instruction's opcode and operands
//! encoded ([`encode_opcode`], [`encode_operand`]).

use crate::image::Image;

/// A script program others import, as the supported build has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Library {
    pub hash: u32,
    /// Its code's length, as the program says.
    pub code_length: u32,
}

/// The script store (offsets in the image): its pool, the pool's entry size and capacity, and
/// its name hash map: entries, buckets and the number of buckets.
const POOL: u64 = 0x9DD_7C00;
const POOL_STRIDE_AT: u64 = 0x9DD_7C08;
const POOL_CAPACITY_AT: u64 = 0x9DD_7C0C;
const ENTRIES: u64 = 0x9DD_7C48;
const BUCKETS: u64 = 0x9DD_7C58;
const BUCKET_COUNT: u64 = 0x9DD_7C60;
/// Bytes per pool entry; the program pointer is its first field.
pub const POOL_STRIDE: u32 = 0x38;
/// A slot's low 22 bits are its index; all ones is none.
const SLOT_MASK: u32 = 0x3F_FFFF;
/// More links than this in one bucket's chain is not the store.
const MAX_CHAIN: usize = 4096;
/// The type of a script program (offset of its vtable in the image).
const PROGRAM_VTABLE: u64 = 0x654_FD08;

/// Where a program keeps what is checked.
mod field {
    pub const HASH: u64 = 0x10;
    pub const CODE: u64 = 0xE8;
    pub const CODE_LENGTH: u64 = 0xF8;
}

/// What an opcode's two bytes are multiplied by to read it, and its inverse.
const OPCODE_KEY: u16 = 0x3315;
const OPCODE_INVERSE: u16 = 0x843D;
/// What an operand byte is multiplied by to read it, and its inverse.
const OPERAND_KEY: u8 = 0x6D;
const OPERAND_INVERSE: u8 = 0x65;
/// An operand byte's mask: this, xored with [`OPERAND_MASK_STEP`] times the byte's index.
const OPERAND_MASK_BASE: u8 = 0x85;
const OPERAND_MASK_STEP: usize = 0x11;
/// A bucket of the store's hash table: the u32 index of its first entry.
const BUCKET_BYTES: u64 = 4;
/// An entry of the store's hash table: 12 bytes, `{hash, slot, next}` (u32s).
const ENTRY_BYTES: usize = 12;
const ENTRY_SLOT: usize = 4;
const ENTRY_NEXT: usize = 8;

/// An opcode as the program holds it.
pub const fn encode_opcode(opcode: u16) -> [u8; 2] {
    opcode.wrapping_mul(OPCODE_INVERSE).to_le_bytes()
}

/// An opcode read from the program.
pub const fn decode_opcode(raw: [u8; 2]) -> u16 {
    u16::from_le_bytes(raw).wrapping_mul(OPCODE_KEY)
}

/// The mask of an instruction's `index`th operand byte.
const fn mask(index: usize) -> u8 {
    OPERAND_MASK_BASE ^ ((OPERAND_MASK_STEP * index) as u8)
}

/// Operand byte `index` of an instruction as the program holds it.
pub const fn encode_operand(value: u8, index: usize) -> u8 {
    value.wrapping_mul(OPERAND_INVERSE) ^ mask(index)
}

/// Operand byte `index` read from the program.
pub const fn decode_operand(raw: u8, index: usize) -> u8 {
    (raw ^ mask(index)).wrapping_mul(OPERAND_KEY)
}

/// Why the program's code was not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    #[error("the game's script store is not laid out as expected")]
    Store,
    #[error("the script library is not loaded")]
    NotLoaded,
    #[error("the script library is not the program expected")]
    Program,
}

impl Library {
    /// The address of its code, while the game has it loaded.
    pub fn code(&self, image: &Image) -> Result<u64, Missing> {
        let stride = image
            .read_u32(image.at(POOL_STRIDE_AT))
            .ok_or(Missing::Store)?;
        let capacity = image
            .read_u32(image.at(POOL_CAPACITY_AT))
            .ok_or(Missing::Store)?;
        let pool = image.read_u64(image.at(POOL)).ok_or(Missing::Store)?;
        let entries = image.read_u64(image.at(ENTRIES)).ok_or(Missing::Store)?;
        let buckets = image.read_u64(image.at(BUCKETS)).ok_or(Missing::Store)?;
        let count = image
            .read_u32(image.at(BUCKET_COUNT))
            .ok_or(Missing::Store)?;
        if stride != POOL_STRIDE || capacity == 0 || count == 0 || pool == 0 {
            return Err(Missing::Store);
        }
        let mut link = image
            .read_u32(buckets + BUCKET_BYTES * u64::from(self.hash % count))
            .ok_or(Missing::Store)?;
        let mut slot = None;
        for _ in 0..MAX_CHAIN {
            if link == u32::MAX {
                break;
            }
            let entry = image
                .read::<ENTRY_BYTES>(entries + ENTRY_BYTES as u64 * u64::from(link))
                .ok_or(Missing::Store)?;
            let word =
                |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().expect("4 bytes"));
            if word(0) == self.hash {
                slot = Some(word(ENTRY_SLOT));
                break;
            }
            link = word(ENTRY_NEXT);
        }
        let slot = slot.ok_or(Missing::Store)?;
        let index = slot & SLOT_MASK;
        if slot == u32::MAX || index == SLOT_MASK || index >= capacity {
            return Err(Missing::NotLoaded);
        }
        let program = image
            .read_u64(pool + u64::from(index) * u64::from(POOL_STRIDE))
            .filter(|program| *program != 0)
            .ok_or(Missing::NotLoaded)?;
        let vtable = image.read_u64(program).ok_or(Missing::Program)?;
        let hash = image.read_u32(program + field::HASH);
        let length = image.read_u32(program + field::CODE_LENGTH);
        if vtable != image.at(PROGRAM_VTABLE)
            || hash != Some(self.hash)
            || length != Some(self.code_length)
        {
            return Err(Missing::Program);
        }
        image
            .read_u64(program + field::CODE)
            .filter(|code| *code != 0)
            .ok_or(Missing::Program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_encoding_reads_back() {
        assert_eq!(OPCODE_KEY.wrapping_mul(OPCODE_INVERSE), 1);
        assert_eq!(OPERAND_KEY.wrapping_mul(OPERAND_INVERSE), 1);
        for opcode in [0u16, 1, 505, u16::MAX] {
            assert_eq!(decode_opcode(encode_opcode(opcode)), opcode);
        }
        for index in 0..8 {
            for value in 0..=u8::MAX {
                assert_eq!(decode_operand(encode_operand(value, index), index), value);
            }
        }
    }

    #[test]
    fn the_offsets_are_inside_the_image() {
        for offset in [
            POOL,
            POOL_STRIDE_AT,
            POOL_CAPACITY_AT,
            ENTRIES,
            BUCKETS,
            BUCKET_COUNT,
            PROGRAM_VTABLE,
        ] {
            assert!(offset > 0x1000 && offset + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
    }
}

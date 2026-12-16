// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pause map's "Explore Leonida" entry: the game's fallback when the story offers nothing.
//!
//! The story's map library (program [`PROGRAM_HASH`], imported only by `story000`) has one
//! function that asks the story how many objectives it offers: more than none, it returns; none,
//! it builds a single fallback entry (the game's text "Explore Leonida", with a blip). In free
//! roam the story never offers anything, so the map always shows that entry. The branch that
//! decides, `brz_short` at code offset [`SITE`], jumps over the function's `return` to the
//! building part when the count is zero. Pointed at the `return` instead (its operand 3 made 1),
//! both ways return and the entry is never built ([`Patch::Removed`]); put back, the game's
//! own behaviour returns ([`Patch::Game`]).
//!
//! Finding the program: the game's script store keeps its programs by slot. A program's name
//! hash gives its slot through the store's hash map (`{u32 hash, u32 slot, u32 next}` entries,
//! the same lookup `DOES_SCRIPT_WITH_NAME_HASH_EXIST` makes), and the slot its entry in the
//! store's pool ([`POOL_STRIDE`] bytes each, the program first). The program keeps its name hash
//! and a pointer to its code, which is held as the program file has it: each instruction's
//! opcode and operands encoded ([`encode_opcode`], [`encode_operand`]).
//!
//! Nothing is written unless every check passes: the store's layout, the program's type, hash
//! and code length, and the nine bytes around the branch being exactly the game's or exactly
//! ours, in memory that may be written. Anything else is [`Patch::Unknown`] and left alone.

use crate::image::Image;

/// The story's map library.
pub const PROGRAM_HASH: u32 = 0x0E8E_47D1;
/// Its code length, as the program says.
pub const CODE_LENGTH: u32 = 0x44_C5CF;
/// The `brz_short` that decides, in code offsets.
pub const SITE: u32 = 0x13_766D;
/// The checked window starts two instructions before it (`push_0`, `cgt_i32`) and ends with the
/// `return` after it.
pub const WINDOW_START: u32 = SITE - 4;
pub const WINDOW: usize = 9;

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

/// The VM's opcodes in the window.
const PUSH_0: u16 = 33;
const CGT_I32: u16 = 205;
const BRZ_SHORT: u16 = 160;
const RETURN: u16 = 144;
/// The branch's operand: the game's (over the `return`), and ours (onto it).
const GAME_REL: u8 = 3;
const REMOVED_REL: u8 = 1;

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

/// The window with the branch's operand `rel`.
pub const fn window(rel: u8) -> [u8; WINDOW] {
    let push = encode_opcode(PUSH_0);
    let compare = encode_opcode(CGT_I32);
    let branch = encode_opcode(BRZ_SHORT);
    let leave = encode_opcode(RETURN);
    [
        push[0],
        push[1],
        compare[0],
        compare[1],
        branch[0],
        branch[1],
        encode_operand(rel, 0),
        leave[0],
        leave[1],
    ]
}

/// The window as the game has it, and with the entry removed.
pub const GAME: [u8; WINDOW] = window(GAME_REL);
pub const REMOVED: [u8; WINDOW] = window(REMOVED_REL);
/// The one byte that differs, within the window.
pub const OPERAND_AT: usize = 6;

/// The state of the branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patch {
    /// The game's own: the entry is built when the story offers nothing.
    Game,
    /// Ours: the entry is never built.
    Removed,
    /// Not what either should be: left alone.
    Unknown,
}

/// What the window's bytes say.
pub fn state(bytes: &[u8; WINDOW]) -> Patch {
    if *bytes == GAME {
        Patch::Game
    } else if *bytes == REMOVED {
        Patch::Removed
    } else {
        Patch::Unknown
    }
}

/// The byte to write for `want`, if the window is in a state it can go from.
pub fn change(bytes: &[u8; WINDOW], want: Patch) -> Option<u8> {
    match (state(bytes), want) {
        (Patch::Unknown, _) | (_, Patch::Unknown) => None,
        (Patch::Game, Patch::Removed) => Some(REMOVED[OPERAND_AT]),
        (Patch::Removed, Patch::Game) => Some(GAME[OPERAND_AT]),
        _ => None,
    }
}

/// Why the program's code was not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    #[error("the game's script store is not laid out as expected")]
    Store,
    #[error("the map library is not loaded")]
    NotLoaded,
    #[error("the map library is not the program expected")]
    Program,
}

/// The address of the map library's code, while the game has it loaded.
pub fn code(image: &Image) -> Result<u64, Missing> {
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
        .read_u32(buckets + BUCKET_BYTES * u64::from(PROGRAM_HASH % count))
        .ok_or(Missing::Store)?;
    let mut slot = None;
    for _ in 0..MAX_CHAIN {
        if link == u32::MAX {
            break;
        }
        let entry = image
            .read::<ENTRY_BYTES>(entries + ENTRY_BYTES as u64 * u64::from(link))
            .ok_or(Missing::Store)?;
        let word = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().expect("4 bytes"));
        if word(0) == PROGRAM_HASH {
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
        || hash != Some(PROGRAM_HASH)
        || length != Some(CODE_LENGTH)
    {
        return Err(Missing::Program);
    }
    image
        .read_u64(program + field::CODE)
        .filter(|code| *code != 0)
        .ok_or(Missing::Program)
}

/// What [`apply`] found or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The branch already was as wanted.
    Already(Patch),
    /// Changed to the state wanted.
    Changed(Patch),
    /// The library is not there now (not loaded yet).
    Missing(Missing),
    /// The bytes are neither the game's nor ours: nothing written.
    Unexpected([u8; WINDOW]),
    /// The memory cannot be written: nothing written.
    ReadOnly,
}

/// Put the branch in state `want` (`Game` or `Removed`), if every check passes.
///
/// # Safety
/// On the game's main thread, where the game's scripts run, so no script is inside the function
/// while its byte changes.
pub unsafe fn apply(image: &Image, want: Patch) -> Applied {
    let code = match code(image) {
        Ok(code) => code,
        Err(missing) => return Applied::Missing(missing),
    };
    let at = code + u64::from(WINDOW_START);
    let Some(bytes) = image.read::<WINDOW>(at) else {
        return Applied::Missing(Missing::Program);
    };
    if state(&bytes) == want {
        return Applied::Already(want);
    }
    let Some(byte) = change(&bytes, want) else {
        return Applied::Unexpected(bytes);
    };
    let target = at + OPERAND_AT as u64;
    if !crate::memory::writable(target) {
        return Applied::ReadOnly;
    }
    // SAFETY: the address was just read as the branch's operand of the program the store holds,
    // in committed writable memory; one byte, on the thread the scripts run on.
    unsafe { std::ptr::write_volatile(target as *mut u8, byte) };
    match image.read::<WINDOW>(at).map(|bytes| state(&bytes)) {
        Some(now) if now == want => Applied::Changed(want),
        Some(_) | None => Applied::Unexpected(image.read::<WINDOW>(at).unwrap_or([0; WINDOW])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nine bytes as the program file of the supported build has them.
    const FILE: [u8; WINDOW] = [0xDD, 0x0B, 0xD9, 0xE4, 0x20, 0xA6, 0xAA, 0x50, 0x62];

    #[test]
    fn the_encoding_reads_back_and_matches_the_program() {
        assert_eq!(OPCODE_KEY.wrapping_mul(OPCODE_INVERSE), 1);
        assert_eq!(OPERAND_KEY.wrapping_mul(OPERAND_INVERSE), 1);
        for opcode in [0u16, 1, PUSH_0, CGT_I32, BRZ_SHORT, RETURN, 505, u16::MAX] {
            assert_eq!(decode_opcode(encode_opcode(opcode)), opcode);
        }
        for index in 0..8 {
            for value in 0..=u8::MAX {
                assert_eq!(decode_operand(encode_operand(value, index), index), value);
            }
        }
        assert_eq!(GAME, FILE);
        // Read back as instructions: push_0, cgt_i32, brz_short 3 (past the return), return.
        let ops = [
            [FILE[0], FILE[1]],
            [FILE[2], FILE[3]],
            [FILE[4], FILE[5]],
            [FILE[7], FILE[8]],
        ];
        assert_eq!(ops.map(decode_opcode), [PUSH_0, CGT_I32, BRZ_SHORT, RETURN]);
        assert_eq!(decode_operand(FILE[OPERAND_AT], 0), GAME_REL);
    }

    #[test]
    fn removed_branches_onto_the_return_and_only_its_operand_changes() {
        assert_eq!(decode_operand(REMOVED[OPERAND_AT], 0), REMOVED_REL);
        let differ: Vec<usize> = (0..WINDOW).filter(|&i| GAME[i] != REMOVED[i]).collect();
        assert_eq!(differ, [OPERAND_AT]);
        // A short branch lands `rel` bytes after its opcode: the game's past the `return` (two
        // bytes), ours on it.
        let operand = WINDOW_START + u32::try_from(OPERAND_AT).unwrap();
        let return_at = operand + 1;
        assert_eq!(operand + u32::from(REMOVED_REL), return_at);
        assert_eq!(operand + u32::from(GAME_REL), return_at + 2);
    }

    #[test]
    fn changes_only_from_a_known_state_and_both_ways() {
        assert_eq!(state(&GAME), Patch::Game);
        assert_eq!(state(&REMOVED), Patch::Removed);
        assert_eq!(change(&GAME, Patch::Removed), Some(REMOVED[OPERAND_AT]));
        assert_eq!(change(&REMOVED, Patch::Game), Some(GAME[OPERAND_AT]));
        // Already there: nothing to write (applying twice is the same as once).
        assert_eq!(change(&GAME, Patch::Game), None);
        assert_eq!(change(&REMOVED, Patch::Removed), None);
        // Anything else is left alone.
        let mut other = GAME;
        other[0] ^= 1;
        assert_eq!(state(&other), Patch::Unknown);
        assert_eq!(change(&other, Patch::Removed), None);
        let mut other = GAME;
        other[OPERAND_AT] = encode_operand(2, 0);
        assert_eq!(change(&other, Patch::Game), None);
        assert_eq!(change(&GAME, Patch::Unknown), None);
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
        assert!(WINDOW_START + WINDOW as u32 <= CODE_LENGTH);
    }
}

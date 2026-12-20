// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pools whose handles natives take as plain numbers ([`sites::script_pools`]), read
//! without calling the game: a pool's capacity and live mask, and one slot's word.
//!
//! They are pools of the same class as the entity pools ([`crate::pools`]; header from
//! `+0x1895E90`): the first slot at `+0x00`, the slot size (u32) at `+0x08`, the capacity (u32)
//! at `+0x0C`, a u32 word per slot at `+0x28` and the live mask (u32) at `+0x30`, set to
//! `0xFFFFFF` by the constructor. A slot is in use when its word has every bit of the live mask;
//! bits 24 to 30 of the word are its generation. Every read goes through [`Memory`] (the guarded
//! read in the game), takes no game lock and cannot fault. The capacity never changes after the
//! pool is made, so reading it outside the game's lock is sound; a slot's word can change under
//! a reader exactly as it can under the game's own unlocked lookup.
//!
//! [`sites::script_pools`]: crate::hooks::sites::script_pools

use crate::hooks::decode::Memory;
use crate::pools::{Untrusted, header};

/// The live mask the pool constructor writes (`+0x1895E90`: `mov dword [rsi + 0x30], 0xffffff`).
pub const LIVE_MASK: u32 = 0xFF_FFFF;
/// The most slots such a pool may have: a handle's slot is 24 bits (`slot << 8 | generation`).
pub const MAX_CAPACITY: u32 = 0xFF_FFFF;
/// The low bits that are zero in a 4-byte aligned address (the slot words).
const ALIGNED_4: u64 = 0x3;
/// The bytes of a slot's word.
const WORD_BYTES: u64 = 4;

/// What a check needs of a pool, as read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptPool {
    pub capacity: u32,
    pub live: u32,
    /// The address of the slot words.
    pub words: u64,
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("8 bytes"))
}

/// The pool whose pointer is at `pointer_at` (the image base plus a [`sites::script_pools`]
/// offset), refused unless its header is what this build makes: a pointer, a readable header,
/// the slot size `slot_size`, a capacity from 1 to [`MAX_CAPACITY`], the live mask
/// [`LIVE_MASK`] and the slot words at an aligned heap address.
///
/// [`sites::script_pools`]: crate::hooks::sites::script_pools
pub fn script_pool(
    memory: &impl Memory,
    pointer_at: u64,
    slot_size: u32,
) -> Result<ScriptPool, Untrusted> {
    let address = memory.u64(pointer_at).ok_or(Untrusted::NoPool)?;
    if address == 0 {
        return Err(Untrusted::NoPool);
    }
    let bytes = memory
        .bytes::<{ header::LENGTH }>(address)
        .ok_or(Untrusted::Unreadable)?;
    let pool = ScriptPool {
        capacity: u32_at(&bytes, header::CAPACITY),
        live: u32_at(&bytes, header::LIVE),
        words: u64_at(&bytes, header::WORDS),
    };
    let why = if u32_at(&bytes, header::STRIDE) != slot_size {
        Some("its slot size is not the one this build makes")
    } else if pool.capacity == 0 || pool.capacity > MAX_CAPACITY {
        Some("its capacity is out of range")
    } else if pool.live != LIVE_MASK {
        Some("its live mask is not the one this build makes")
    } else if !crate::image::HEAP.contains(&pool.words) || pool.words & ALIGNED_4 != 0 {
        Some("its slot words are not at a heap address")
    } else {
        None
    };
    match why {
        Some(why) => Err(Untrusted::Header(why)),
        None => Ok(pool),
    }
}

/// The word of `slot`, if the slot is inside the pool and its word can be read.
pub fn word(memory: &impl Memory, pool: &ScriptPool, slot: u32) -> Option<u32> {
    if slot >= pool.capacity {
        return None;
    }
    memory.u32(pool.words + u64::from(slot) * WORD_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;

    const POINTER_AT: u64 = 0x1000;
    const HEADER: u64 = 0x2_0000;
    const WORDS: u64 = 0x3_0000;
    const SLOT: u32 = 0x20;
    const CAPACITY: u32 = 4;

    /// A pool of [`CAPACITY`] slots whose words are 10, 11, 12, 13.
    fn memory() -> Blocks {
        let mut memory = Blocks::default();
        memory.block(POINTER_AT, 8);
        memory.put(POINTER_AT, &HEADER.to_le_bytes());
        memory.block(HEADER, header::LENGTH);
        memory.put(HEADER + header::STRIDE as u64, &SLOT.to_le_bytes());
        memory.put(HEADER + header::CAPACITY as u64, &CAPACITY.to_le_bytes());
        memory.put(HEADER + header::WORDS as u64, &WORDS.to_le_bytes());
        memory.put(HEADER + header::LIVE as u64, &LIVE_MASK.to_le_bytes());
        memory.block(WORDS, CAPACITY as usize * 4);
        for slot in 0..CAPACITY {
            memory.put(WORDS + u64::from(slot) * 4, &(10 + slot).to_le_bytes());
        }
        memory
    }

    fn with(at: usize, bytes: &[u8]) -> Blocks {
        let mut memory = memory();
        memory.put(HEADER + at as u64, bytes);
        memory
    }

    #[test]
    fn a_good_header_reads_and_its_words_are_found_inside_it_only() {
        let memory = memory();
        let pool = script_pool(&memory, POINTER_AT, SLOT).unwrap();
        assert_eq!(
            pool,
            ScriptPool {
                capacity: CAPACITY,
                live: LIVE_MASK,
                words: WORDS
            }
        );
        assert_eq!(word(&memory, &pool, 0), Some(10));
        assert_eq!(word(&memory, &pool, CAPACITY - 1), Some(13));
        assert_eq!(word(&memory, &pool, CAPACITY), None);
        assert_eq!(word(&memory, &pool, u32::MAX), None);
    }

    #[test]
    fn a_pool_that_does_not_look_right_is_refused() {
        let mut empty = memory();
        empty.put(POINTER_AT, &0u64.to_le_bytes());
        assert_eq!(
            script_pool(&empty, POINTER_AT, SLOT),
            Err(Untrusted::NoPool)
        );
        assert_eq!(
            script_pool(&memory(), POINTER_AT + 0x100, SLOT),
            Err(Untrusted::NoPool)
        );
        let mut nowhere = memory();
        nowhere.put(POINTER_AT, &0x9_0000u64.to_le_bytes());
        assert_eq!(
            script_pool(&nowhere, POINTER_AT, SLOT),
            Err(Untrusted::Unreadable)
        );
        assert!(matches!(
            script_pool(&memory(), POINTER_AT, 0x60),
            Err(Untrusted::Header(_))
        ));
        for bad in [
            with(header::CAPACITY, &0u32.to_le_bytes()),
            with(header::CAPACITY, &0x100_0000u32.to_le_bytes()),
            with(header::LIVE, &0xFFFFu32.to_le_bytes()),
            with(header::WORDS, &(WORDS + 2).to_le_bytes()),
            with(header::WORDS, &0x100u64.to_le_bytes()),
        ] {
            assert!(matches!(
                script_pool(&bad, POINTER_AT, SLOT),
                Err(Untrusted::Header(_))
            ));
        }
    }
}

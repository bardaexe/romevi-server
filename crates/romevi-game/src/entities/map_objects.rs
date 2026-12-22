// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own map objects (a display case, a till, a crate) near a place, read from the
//! object pool without calling the game, with whether each is broken or looted. Every read goes
//! through [`Memory`] and is refused ([`Untrusted`]) rather than guessed, as the census is
//! ([`crate::pools`]).
//!
//! What this build shows (offsets from the image base, read with a disassembler and checked in a
//! dump of the running game, `docs/design/NATIVES-TRACED.md`, "Map objects"):
//!
//! - **The object pool** is entry [`OBJECT`] (4) of the pool table ([`sites::POOLS`]), the same
//!   kind of pool as the vehicles' and the peds': in the dump its slots are `0x110` bytes, every
//!   live slot's kind byte (`+0x30`) is 4 and its handle's type bits are 4.
//! - **Broken:** `HAS_OBJECT_BEEN_BROKEN`'s worker (`+0x4C1EB80`) answers bit 1 (value
//!   [`BROKEN_BIT`]) of the dword at [`field::BROKEN_WORD`].
//! - **Looted:** `_IS_ENTITY_FULLY_LOOTED`'s worker (`+0x3C2C6D0`) answers bit 0 of the byte at
//!   [`field::LOOTED_BYTE`].
//! - **The model:** the archetype is at [`field::ARCHETYPE`], and the 64-bit model key at
//!   [`archetype::MODEL_KEY`] of it (`+0xC5166F`).
//!
//! The three reads are vouched for by the bytes of the game's own code that make them
//! ([`CODES`]); another build has the feature do nothing ([`supported`]).

use std::sync::OnceLock;

use crate::hooks::decode::Memory;
use crate::hooks::sites;
use crate::image::Image;
use crate::pools::{self, Untrusted};
use crate::ui::code::{self, Code};

/// The object pool's entry in the pool table, and an object's kind byte and handle type.
pub const OBJECT: u8 = 4;

/// Fields of an object.
pub mod field {
    /// The dword whose [`super::BROKEN_BIT`] is "broken" (`HAS_OBJECT_BEEN_BROKEN`'s worker,
    /// `+0x4C1EBAC`: `mov ecx, [rax+0xB0]`).
    pub const BROKEN_WORD: u64 = 0xB0;
    /// The byte whose [`super::LOOTED_BIT`] is "fully looted" (`_IS_ENTITY_FULLY_LOOTED`'s
    /// worker, `+0x3C2C6F9`: `mov al, [rax+0xEE]`).
    pub const LOOTED_BYTE: u64 = 0xEE;
    /// The object's archetype (in the dump, for every one of 4,000 objects, what
    /// `GET_ENTITY_MODEL`'s lookup returns for the archetype's id).
    pub const ARCHETYPE: u64 = 0x20;
}

/// Fields of an archetype.
pub mod archetype {
    /// The 64-bit model key (`+0xC5166F`: `mov rax, [rax+0x60]`).
    pub const MODEL_KEY: u64 = 0x60;
}

/// "Broken" in [`field::BROKEN_WORD`] (`HAS_OBJECT_BEEN_BROKEN`: bit 1).
pub const BROKEN_BIT: u32 = 2;
/// "Fully looted" in [`field::LOOTED_BYTE`] (`_IS_ENTITY_FULLY_LOOTED`: bit 0).
pub const LOOTED_BIT: u8 = 1;

/// The state bits an object read here has: broken, looted (`romevi_session`'s map object
/// state has the same values).
pub mod state {
    pub const BROKEN: u8 = 1;
    pub const LOOTED: u8 = 2;
}

/// The byte runs of the game's code that make the three reads, checked once before the first.
pub const CODES: [Code; 3] = [
    Code {
        name: "an object's broken word",
        rva: 0x4C1_EBAC,
        bytes: "8B 88 B0 00 00 00",
    },
    Code {
        name: "an entity's looted byte",
        rva: 0x3C2_C6F9,
        bytes: "8A 80 EE 00 00 00",
    },
    Code {
        name: "an archetype's model key",
        rva: 0xC5_166F,
        bytes: "48 8B 40 60",
    },
];

/// One map object near the place asked about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub address: u64,
    /// Its own pool handle, which names its slot's generation.
    pub handle: u32,
    pub position: [f32; 3],
    /// Where its front points, in radians from the world's x axis.
    pub heading: f32,
    /// [`state`]'s bits.
    pub state: u8,
    pub archetype: u64,
}

/// Whether this game's code reads objects as this module does (checked once; another build is
/// logged once and has the feature do nothing).
pub fn supported(image: &Image) -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let missing: Vec<&str> = CODES
            .iter()
            .filter(|code| !code::matches(code, |rva, out| image.read_into(image.at(rva), out)))
            .map(|code| code.name)
            .collect();
        if !missing.is_empty() {
            tracing::warn!(
                "map objects: this game build does not have {}; broken and looted objects are not shared",
                missing.join(", ")
            );
        }
        missing.is_empty()
    })
}

/// The state bits of an object's bytes.
fn state_of(entity: &[u8; pools::field::READ]) -> u8 {
    let at = field::BROKEN_WORD as usize;
    let word = u32::from_le_bytes(entity[at..at + 4].try_into().expect("4 bytes"));
    let looted = entity[field::LOOTED_BYTE as usize];
    let mut state = 0;
    if word & BROKEN_BIT != 0 {
        state |= state::BROKEN;
    }
    if looted & LOOTED_BIT != 0 {
        state |= state::LOOTED;
    }
    state
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// The live objects within `radius` of `centre`, from the pool table at `table` (the image
/// base plus [`sites::POOLS`]). Refused as a census is when the pool does not add up.
pub fn near(
    memory: &impl Memory,
    table: u64,
    centre: [f32; 3],
    radius: f32,
) -> Result<Vec<Seen>, Untrusted> {
    let pool = pools::pool(memory, pools::slot_of(table, OBJECT))?;
    let mut seen = Vec::new();
    pools::each_live(memory, &pool, OBJECT, |address, handle, entity| {
        let pose: &[u8; crate::player::POSE_LEN] = entity
            [pools::field::POSE as usize..pools::field::POSE as usize + crate::player::POSE_LEN]
            .try_into()
            .expect("a pose block");
        let Some(crate::player::Pose { position, heading }) = crate::player::decode(pose) else {
            return false;
        };
        if distance(position, centre) <= radius {
            let at = field::ARCHETYPE as usize;
            seen.push(Seen {
                address,
                handle,
                position,
                heading,
                state: state_of(entity),
                archetype: u64::from_le_bytes(entity[at..at + 8].try_into().expect("8 bytes")),
            });
        }
        true
    })?;
    Ok(seen)
}

/// The 64-bit model key of the archetype at `archetype`; none when it cannot be read or is 0.
pub fn model_key(memory: &impl Memory, archetype: u64) -> Option<u64> {
    if !crate::image::HEAP.contains(&archetype) {
        return None;
    }
    memory
        .u64(archetype + archetype::MODEL_KEY)
        .filter(|key| *key != 0)
}

/// Where the pool table is in the running game.
pub fn table(base: u64) -> u64 {
    base + sites::POOLS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;
    use crate::pools::tests::{POOLS, STRIDE, header};

    const OBJECT_POOL: u64 = 0x1_2200;
    const OBJECT_WORDS: u64 = 0x1_3200;
    const OBJECTS: u64 = 0x70_0000;
    const ARCHETYPE: u64 = 0x80_0000;
    const MODEL: u64 = 0xF00D_0000_0000_BEEF;
    const LIVE: u32 = 0xC000_0000;

    /// A live object in `slot` at `at` with the broken word and looted byte given.
    fn object(m: &mut Blocks, slot: u32, at: [f32; 3], broken: u32, looted: u8) {
        let word = LIVE | 3 << 17;
        m.put(OBJECT_WORDS + u64::from(slot) * 4, &word.to_le_bytes());
        let address = OBJECTS + u64::from(slot) * STRIDE;
        m.put(address + 0x30, &[OBJECT]);
        m.put(address + 0x30 + 32, &1.0f32.to_le_bytes());
        for (i, v) in at.iter().enumerate() {
            m.put(address + 0x30 + 64 + 4 * i as u64, &v.to_le_bytes());
        }
        m.put(
            address + 0x9C,
            &pools::handle(OBJECT, slot, word).to_le_bytes(),
        );
        m.put(address + field::BROKEN_WORD, &broken.to_le_bytes());
        m.put(address + field::LOOTED_BYTE, &[looted]);
        m.put(address + field::ARCHETYPE, &ARCHETYPE.to_le_bytes());
    }

    /// An object pool with a whole case at 1 m, a broken and looted one at 10 m, and one at
    /// 100 m.
    fn shop() -> Blocks {
        let mut m = Blocks::default();
        m.block(POOLS, 0x100);
        m.put(POOLS + 4 * 8, &OBJECT_POOL.to_le_bytes());
        header(&mut m, OBJECT_POOL, OBJECTS, OBJECT_WORDS, 3);
        object(&mut m, 0, [1.0, 0.0, 0.0], 0x10, 0x4);
        object(&mut m, 2, [10.0, 0.0, 0.0], 0x12, 0x5);
        object(&mut m, 5, [100.0, 0.0, 0.0], 0, 0);
        m.block(ARCHETYPE, 0x80);
        m.put(ARCHETYPE + archetype::MODEL_KEY, &MODEL.to_le_bytes());
        m
    }

    #[test]
    fn near_finds_the_objects_within_the_radius_with_their_bits() {
        let m = shop();
        let seen = near(&m, POOLS, [0.0; 3], 25.0).unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[0].address, OBJECTS);
        assert_eq!(seen[0].state, 0);
        assert_eq!(seen[0].handle, pools::handle(OBJECT, 0, LIVE | 3 << 17));
        assert_eq!(seen[1].position, [10.0, 0.0, 0.0]);
        assert_eq!(seen[1].state, state::BROKEN | state::LOOTED);
        assert_eq!(seen[1].archetype, ARCHETYPE);
        assert_eq!(near(&m, POOLS, [100.0, 0.0, 0.0], 1.0).unwrap().len(), 1);
    }

    #[test]
    fn a_model_key_is_read_from_the_archetype() {
        let m = shop();
        assert_eq!(model_key(&m, ARCHETYPE), Some(MODEL));
        assert_eq!(model_key(&m, 0), None);
        assert_eq!(model_key(&m, 0x7777_0000), None);
    }

    #[test]
    fn an_object_pool_that_does_not_add_up_is_refused() {
        let mut m = shop();
        m.put(OBJECT_POOL + 0x10, &4u32.to_le_bytes());
        assert_eq!(
            near(&m, POOLS, [0.0; 3], 25.0),
            Err(Untrusted::Count { marked: 3, used: 4 })
        );
        // A slot of another kind is skipped, not taken for an object.
        let mut m = shop();
        m.put(OBJECTS + 0x30, &[2]);
        let seen = near(&m, POOLS, [0.0; 3], 25.0).unwrap();
        assert_eq!(seen.len(), 1);
    }

    #[test]
    fn the_codes_cover_the_three_reads() {
        for code in CODES {
            assert!(!code::runs(code.bytes).is_empty(), "{}", code.name);
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A model's size and bones, read from the game's memory without calling the game and without an
//! entity of it. Every read goes through [`Memory`] and is refused rather than guessed.
//!
//! What this build shows (offsets from the image base, read with a disassembler, and followed in a
//! dump of the running game from every live vehicle's, ped's and object's model key to the same
//! archetype and skeleton data the entity itself has):
//!
//! - **The archetype of a model key** (`+0xBF810`, what `GET_MODEL_DIMENSIONS` calls): a table of
//!   [`BUCKETS`] buckets of [`BUCKET_BYTES`] at [`TABLE`], by the key's remainder. A bucket has a
//!   count at `+0x0C`, its keys at `*(+0x10)` and an id for each at `*(+0x20)`. The archetypes are
//!   in a pool ([`ARCHETYPES`]) by the id's low 22 bits.
//! - **The box** is the archetype's two vectors at `+0x30` and `+0x40` (`+0x20A175B`).
//! - **The skeleton data** (`GET_ENTITY_BONE_INDEX_BY_NAME` for an entity without a skeleton of its
//!   own, `+0x3C30C13`): an archetype of kind 1 (the low three bits of `+0x84`) has an id at
//!   `+0x58` into the fragments' store ([`FRAGMENTS`]); the fragment's drawable is at `+0x18`, and
//!   the drawable's skeleton data at `+0x18`. It is there while the model is loaded.
//! - **Skeleton data** has its bone count (u16) at `+0x6C`, the parents (i16) at `*(+0x40)` and
//!   the bones at `*(+0x28)`, [`BONE_BYTES`] each: the turn from the parent (a quaternion) at 0, the
//!   place from it at `+0x10`, and the name at `*(+0x30)`.

use crate::hooks::decode::Memory;
use crate::ui::code::{self, Code};

/// How many buckets the model table has, and where they are.
const BUCKETS: u64 = 0x76D_5CD4;
const TABLE: u64 = 0x76D_5CD0;
const BUCKET_BYTES: u64 = 0x58;
/// The archetypes: which ids are in use (a bit each), the pool, and an entry's bytes.
const ARCHETYPES: Pool = Pool {
    used: 0x76D_5CC0,
    entries: 0x76D_5C98,
    stride: 0x76D_5CA0,
};
/// The fragments' store: the same three.
const FRAGMENTS: Pool = Pool {
    used: 0xA92_E900,
    entries: 0xA92_E8D8,
    stride: 0xA92_E8E0,
};
/// An id's bits, and the id that is none.
const ID_BITS: u32 = 0x3F_FFFF;
/// The most models one bucket is read with.
const MOST_IN_A_BUCKET: u32 = 4096;
/// The kind (the low three bits) of an archetype whose drawable is a fragment's.
const KIND_BITS: u8 = 7;
const FRAGMENT: u8 = 1;
/// A bone's bytes in the skeleton data.
const BONE_BYTES: usize = 0x50;
/// The longest name read.
const MAX_NAME: usize = 64;

/// Fields of an archetype.
mod archetype {
    pub const LOW: u64 = 0x30;
    pub const HIGH: u64 = 0x40;
    pub const DRAWABLE: u64 = 0x58;
    pub const KIND: u64 = 0x84;
}

/// Fields of a fragment, a drawable and skeleton data.
mod skeleton {
    pub const DRAWABLE: u64 = 0x18;
    pub const DATA: u64 = 0x18;
    pub const BONES: u64 = 0x28;
    pub const PARENTS: u64 = 0x40;
    pub const COUNT: u64 = 0x6C;
}

/// The game's code that makes these reads: another build is not read.
const CODES: [Code; 4] = [
    Code {
        name: "models: the archetype of a key",
        rva: 0xB_F810,
        bytes: "56 57 55 53 48 85 C9 74 4B 44 8B 15",
    },
    Code {
        name: "models: an archetype by its id",
        rva: 0x4E9_29D0,
        bytes: "81 E1 FF FF 3F 00 81 F9 FF FF 3F 00",
    },
    Code {
        name: "models: a fragment by its id",
        rva: 0x3_B530,
        bytes: "81 E2 FF FF 3F 00 41 B8 FF FF FF FF 48 8B 41 60",
    },
    Code {
        name: "models: the bones of an entity without a skeleton",
        rva: 0x3C3_0C13,
        bytes: "48 8B 43 20 8B 48 5C",
    },
];

/// A pool of the game's by id: where it says which ids are used, its entries and their size.
struct Pool {
    used: u64,
    entries: u64,
    stride: u64,
}

impl Pool {
    /// What the entry of `id` points to; none for an id that is none or not in use.
    fn get(&self, memory: &impl Memory, base: u64, id: u32) -> Option<u64> {
        let id = id & ID_BITS;
        if id == ID_BITS {
            return None;
        }
        let used = memory.u8(memory.u64(base + self.used)? + u64::from(id >> 3))?;
        if used >> (id & 7) & 1 == 0 {
            return None;
        }
        let stride = u64::from(memory.u32(base + self.stride)?);
        let entry = memory.u64(base + self.entries)? + u64::from(id) * stride;
        memory.u64(entry).filter(|found| *found != 0)
    }
}

/// A bone in the model's frame, as the model rests.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    /// The bone it hangs from; one before it in the list.
    pub parent: Option<usize>,
    pub place: [f32; 3],
    /// A unit quaternion: `x`, `y`, `z`, `w`.
    pub turn: [f32; 4],
}

/// Whether this game's code makes these reads as this module does.
pub fn supported(memory: &impl Memory, base: u64) -> bool {
    CODES
        .iter()
        .all(|code| code::matches(code, |rva, out| memory.read_into(base + rva, out)))
}

/// The archetype of model `key`; none when the game has no such model.
fn archetype_of(memory: &impl Memory, base: u64, key: u64) -> Option<u64> {
    let buckets = u64::from(memory.u32(base + BUCKETS)?);
    let bucket = base + TABLE + key.checked_rem(buckets)? * BUCKET_BYTES;
    let count = memory
        .u32(bucket + 0x0C)
        .filter(|count| *count <= MOST_IN_A_BUCKET)?;
    let keys = memory.u64(bucket + 0x10)?;
    let at = (0..u64::from(count)).find(|at| memory.u64(keys + at * 8) == Some(key))?;
    let id = memory.u32(memory.u64(bucket + 0x20)? + at * 4)?;
    ARCHETYPES.get(memory, base, id)
}

/// The lowest and the highest corner of model `key`'s box; none when the game has no such model.
pub fn size(memory: &impl Memory, base: u64, key: u64) -> Option<[[f32; 3]; 2]> {
    let found = archetype_of(memory, base, key)?;
    Some([
        memory.vec3(found + archetype::LOW)?,
        memory.vec3(found + archetype::HIGH)?,
    ])
}

/// The bones of model `key`, which is loaded; empty for a model without any.
pub fn bones(memory: &impl Memory, base: u64, key: u64) -> Vec<Bone> {
    skeleton_of(memory, base, key)
        .and_then(|data| read_bones(memory, data))
        .unwrap_or_default()
}

/// The skeleton data of model `key`.
fn skeleton_of(memory: &impl Memory, base: u64, key: u64) -> Option<u64> {
    let found = archetype_of(memory, base, key)?;
    if memory.u8(found + archetype::KIND)? & KIND_BITS != FRAGMENT {
        return None;
    }
    let id = memory.u32(found + archetype::DRAWABLE)?;
    let fragment = FRAGMENTS.get(memory, base, id)?;
    let drawable = memory.u64(fragment + skeleton::DRAWABLE)?;
    memory
        .u64(drawable.checked_add(skeleton::DATA)?)
        .filter(|data| *data != 0)
}

fn read_bones(memory: &impl Memory, data: u64) -> Option<Vec<Bone>> {
    let count = usize::from(u16::from_le_bytes(memory.bytes(data + skeleton::COUNT)?));
    let mut parents = vec![0u8; count * 2];
    let mut raw = vec![0u8; count * BONE_BYTES];
    let whole = memory.read_into(memory.u64(data + skeleton::PARENTS)?, &mut parents)
        && memory.read_into(memory.u64(data + skeleton::BONES)?, &mut raw);
    if !whole {
        return None;
    }
    let mut bones: Vec<Bone> = Vec::with_capacity(count);
    for (index, bone) in raw.as_chunks::<BONE_BYTES>().0.iter().enumerate() {
        let float = |at: usize| f32::from_le_bytes(bone[at..at + 4].try_into().expect("4 bytes"));
        let name = u64::from_le_bytes(bone[0x30..0x38].try_into().expect("8 bytes"));
        let parent = i16::from_le_bytes([parents[index * 2], parents[index * 2 + 1]]);
        let mut turn = std::array::from_fn(|part| float(part * 4));
        let mut place = std::array::from_fn(|part| float(0x10 + part * 4));
        // One that hangs from a bone after it, or whose turn is none, is no skeleton.
        let parent = usize::try_from(parent).ok();
        if parent.is_some_and(|parent| parent >= index) {
            return None;
        }
        turn = crate::pose::math::unit(turn)?;
        if let Some(parent) = parent {
            let above = &bones[parent];
            let from = crate::pose::math::turn(above.turn, place);
            place = std::array::from_fn(|axis| above.place[axis] + from[axis]);
            turn = crate::pose::math::mul(above.turn, turn);
        }
        bones.push(Bone {
            name: name_at(memory, name)?,
            parent,
            place,
            turn,
        });
    }
    Some(bones)
}

/// The text at `address`, up to its end.
fn name_at(memory: &impl Memory, address: u64) -> Option<String> {
    let mut name = String::new();
    for at in 0..MAX_NAME as u64 {
        match memory.u8(address.checked_add(at)?)? {
            0 => return (!name.is_empty()).then_some(name),
            byte if byte.is_ascii_graphic() || byte == b' ' => name.push(char::from(byte)),
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;

    const BASE: u64 = 0;
    const KEY: u64 = 0xF00D_0000_0000_BEEF;
    /// The tests' table: buckets, one archetype, one fragment with two bones.
    const COUNT: u32 = 7;
    const HEAP: u64 = 0x1_0000_0000;

    fn put(m: &mut Blocks, at: u64, bytes: &[u8]) {
        m.block(at, bytes.len());
        m.put(at, bytes);
    }

    fn pool(m: &mut Blocks, pool: &Pool, at: u64, id: u32, entry: u64) {
        put(m, pool.used, &at.to_le_bytes());
        put(m, at, &[1 << id]);
        put(m, pool.entries, &(at + 0x100).to_le_bytes());
        put(m, pool.stride, &8u32.to_le_bytes());
        put(m, at + 0x100 + u64::from(id) * 8, &entry.to_le_bytes());
    }

    fn bone(turn: [f32; 4], place: [f32; 3], name: u64) -> Vec<u8> {
        let mut bytes = vec![0u8; BONE_BYTES];
        for (at, part) in turn.iter().chain(&place).enumerate() {
            bytes[at * 4..at * 4 + 4].copy_from_slice(&part.to_le_bytes());
        }
        bytes[0x30..0x38].copy_from_slice(&name.to_le_bytes());
        bytes
    }

    fn game() -> Blocks {
        let mut m = Blocks::default();
        let bucket = TABLE + KEY % u64::from(COUNT) * BUCKET_BYTES;
        // The bucket count is inside the first bucket's bytes, as in the game.
        m.block(TABLE, u64::from(COUNT) as usize * BUCKET_BYTES as usize);
        m.put(BUCKETS, &COUNT.to_le_bytes());
        m.put(bucket + 0x0C, &2u32.to_le_bytes());
        m.put(bucket + 0x10, &HEAP.to_le_bytes());
        m.put(bucket + 0x20, &(HEAP + 0x40).to_le_bytes());
        put(&mut m, HEAP, &[1u64, KEY].map(u64::to_le_bytes).concat());
        put(
            &mut m,
            HEAP + 0x40,
            &[9u32, 3].map(u32::to_le_bytes).concat(),
        );
        let (found, fragment) = (HEAP + 0x1000, HEAP + 0x3000);
        pool(&mut m, &ARCHETYPES, HEAP + 0x5000, 3, found);
        pool(&mut m, &FRAGMENTS, HEAP + 0x6000, 5, fragment);
        m.block(found, 0x90);
        for (at, corner) in [(0x30, [-1.0f32, -2.0, -0.5]), (0x40, [1.0, 2.0, 1.5])] {
            m.put(found + at, &corner.map(f32::to_le_bytes).concat());
        }
        m.put(found + 0x58, &5u32.to_le_bytes());
        m.put(found + 0x84, &[0x9]);
        let (drawable, data) = (HEAP + 0x3100, HEAP + 0x3200);
        put(&mut m, fragment + 0x18, &drawable.to_le_bytes());
        put(&mut m, drawable + 0x18, &data.to_le_bytes());
        m.block(data, 0x70);
        m.put(data + 0x28, &(HEAP + 0x4000).to_le_bytes());
        m.put(data + 0x40, &(HEAP + 0x3300).to_le_bytes());
        m.put(data + 0x6C, &2u16.to_le_bytes());
        put(
            &mut m,
            HEAP + 0x3300,
            &[-1i16, 0].map(i16::to_le_bytes).concat(),
        );
        put(&mut m, HEAP + 0x3400, b"chassis\0boot\0");
        let half = std::f32::consts::FRAC_1_SQRT_2;
        // The root turned a quarter to the left: what is in front of it is to the left.
        let root = bone([0.0, 0.0, half, half], [0.0, 0.0, 1.0], HEAP + 0x3400);
        let boot = bone([0.0, 0.0, 0.0, 1.0], [0.0, 2.0, 0.5], HEAP + 0x3408);
        put(&mut m, HEAP + 0x4000, &[root, boot].concat());
        m
    }

    #[test]
    fn a_model_s_box_and_bones_are_read_by_its_key() {
        let m = game();
        let corners = [[-1.0, -2.0, -0.5], [1.0, 2.0, 1.5]];
        assert_eq!(size(&m, BASE, KEY), Some(corners));
        assert_eq!(size(&m, BASE, KEY + 1), None);
        let bones = bones(&m, BASE, KEY);
        let names: Vec<&str> = bones.iter().map(|bone| bone.name.as_str()).collect();
        assert_eq!(names, ["chassis", "boot"]);
        assert_eq!((bones[0].parent, bones[1].parent), (None, Some(0)));
        let [x, y, z] = bones[1].place;
        assert!((x + 2.0).abs() < 0.001 && y.abs() < 0.001, "{x} {y}");
        assert!((z - 1.5).abs() < 0.001);
    }

    #[test]
    fn a_model_that_is_not_loaded_has_a_box_and_no_bones() {
        let mut m = game();
        // The fragment's bit is off: its files are not there.
        m.put(HEAP + 0x6000, &[0]);
        assert!(size(&m, BASE, KEY).is_some());
        assert!(bones(&m, BASE, KEY).is_empty());
        // A name that is none, or a parent after its child: nothing is made of it.
        let mut m = game();
        m.put(HEAP + 0x3400, &[1]);
        assert!(bones(&m, BASE, KEY).is_empty());
        let mut m = game();
        m.put(HEAP + 0x3302, &1i16.to_le_bytes());
        assert!(bones(&m, BASE, KEY).is_empty());
    }

    #[test]
    fn the_codes_are_patterns() {
        for code in CODES {
            assert!(!code::runs(code.bytes).is_empty(), "{}", code.name);
        }
    }
}

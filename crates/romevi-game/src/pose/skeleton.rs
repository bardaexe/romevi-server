// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/pose.rs` (`Bone`, `shape`, `parent`, `rig_print`, `slots`, `is_set`) and
// `mods/sixm/src/pool.rs` (`with_skeleton`'s getter and its check). Changed by the ROME VI
// contributors, 2026: the ped is found through the game's own lookup of a script value
// (`crate::hooks::entity_address`) instead of a walk of the pool; the getter is called under
// the native lock through the guarded call; the main thread reads a skeleton with guarded
// reads; named constants; tests.

//! A ped's skeleton as the game keeps it, for this build.
//!
//! A ped's skeleton is what its vtable's `+0xA8` entry gives (the function at [`SKELETON_OF`]).
//! The skeleton holds its buffer (`+0`), how many of its bones every body of its model shares
//! (`+0x1D0`) and how many it has in all (`+0x1D8`). The buffer holds, after a first block of
//! `count + 1` bones, each bone in the body's space: a turn, a place and a scale, 16 bytes each
//! ([`Bone`]). A shared bone's parent is in the model's table (`*(*(skeleton + 0x18) + 0x40)`,
//! one `i16` a bone), any other's in the skeleton's own (`*(skeleton + 0x198)`).
//!
//! While the game builds a body's pose for a frame, it writes each bone's turn and place into
//! pose data (`frame`), at the offsets a map gives: 12 bytes a bone, the place's offset first,
//! then the turn's, each a `u16` count of 4-byte units from the data's start; with the top bit
//! set, the bone has no room there ([`slots`]). A slot holding all ones is not set yet.

use crate::image::{HEAP, Image};

/// The function that gives a ped's skeleton (the ped's vtable `+0xA8`).
pub const SKELETON_OF: u64 = 0x4E2_58A0;
/// Its first bytes in this build: `push rsi; sub rsp, 20h; mov rsi, rcx`.
pub const SKELETON_OF_ENTRY: [u8; 8] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
/// Where a skeleton keeps how many of its bones its model shares.
const SHARED_AT: u64 = 0x1D0;
/// Where a skeleton keeps how many bones it has.
const COUNT_AT: u64 = 0x1D8;
/// Where a skeleton keeps its model's data, and where that keeps the shared bones' parents.
const MODEL_AT: u64 = 0x18;
const MODEL_PARENTS_AT: u64 = 0x40;
/// The most bones a skeleton may have and still be read.
pub const MAX_BONES: usize = 4096;
/// A bone's bytes in the buffer: a turn, a place and a scale of four floats each.
pub const BONE_BYTES: usize = 48;
/// A bone's bytes in the map: the place's offset, the turn's, and what else the game keeps.
const MAP_ENTRY: u64 = 12;
/// The pose data's unit: offsets count 4-byte floats.
const SLOT_UNIT: u64 = 4;
/// An offset with this bit set: the bone has no room in the pose data.
const NO_ROOM: u16 = 0x8000;
/// A slot's first word when the slot is not set.
pub const UNSET: u32 = u32::MAX;

/// A bone in the body's space, as the buffer holds it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bone {
    pub turn: [f32; 4],
    pub place: [f32; 4],
    pub scale: [f32; 4],
}

impl Bone {
    /// The bone from its 48 bytes.
    fn from_bytes(bytes: &[u8]) -> Self {
        let float = |at: usize| {
            f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let four = |from: usize| std::array::from_fn(|k| float(from + 4 * k));
        Bone {
            turn: four(0),
            place: four(16),
            scale: four(32),
        }
    }

    /// The place's three numbers.
    pub fn at(&self) -> [f32; 3] {
        [self.place[0], self.place[1], self.place[2]]
    }
}

/// A skeleton's buffer and bone counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub buffer: u64,
    pub shared: usize,
    pub count: usize,
}

impl Shape {
    /// From what the skeleton holds; none when it cannot be one.
    pub fn new(buffer: u64, shared: u32, count: u32) -> Option<Self> {
        let (shared, count) = (shared as usize, count as usize);
        (buffer != 0 && shared <= count && count < MAX_BONES).then_some(Shape {
            buffer,
            shared,
            count,
        })
    }

    /// Where the bones in the body's space start.
    pub fn bones_at(&self) -> u64 {
        self.buffer + (BONE_BYTES * (self.count + 1)) as u64
    }
}

/// A skeleton's shape, read with guarded reads.
pub fn shape(image: &Image, skeleton: u64) -> Option<Shape> {
    Shape::new(
        image.read_u64(skeleton)?,
        image.read_u32(skeleton + SHARED_AT)?,
        image.read_u32(skeleton + COUNT_AT)?,
    )
}

/// A skeleton's shape, read straight from memory.
///
/// # Safety
/// `skeleton` is a live skeleton of the game's that nothing frees while this reads it (a hook
/// the game is building its pose in).
pub unsafe fn shape_raw(skeleton: u64) -> Option<Shape> {
    // SAFETY: the caller's promise; the skeleton's layout above.
    unsafe {
        Shape::new(
            *(skeleton as *const u64),
            *((skeleton + SHARED_AT) as *const u32),
            *((skeleton + COUNT_AT) as *const u32),
        )
    }
}

/// The parent of each of the skeleton's shared bones (none for the root, or a parent that is not
/// before its child), read with guarded reads.
pub fn parents(image: &Image, skeleton: u64, shape: &Shape) -> Option<Vec<Option<usize>>> {
    let model = image.read_u64(skeleton + MODEL_AT)?;
    let table = image.read_u64(model + MODEL_PARENTS_AT)?;
    if !HEAP.contains(&table) {
        return None;
    }
    let mut bytes = vec![0u8; shape.shared * 2];
    if !image.read_into(table, &mut bytes) {
        return None;
    }
    Some(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .map(|(bone, pair)| {
                let parent = i16::from_le_bytes([pair[0], pair[1]]);
                usize::try_from(parent).ok().filter(|&parent| parent < bone)
            })
            .collect(),
    )
}

/// The shared bones' places and turns in the body's space, read with guarded reads.
pub fn bones(image: &Image, shape: &Shape) -> Option<Vec<Bone>> {
    let mut bytes = vec![0u8; BONE_BYTES * shape.shared];
    image.read_into(shape.bones_at(), &mut bytes).then(|| {
        bytes
            .as_chunks::<BONE_BYTES>()
            .0
            .iter()
            .map(|bone| Bone::from_bytes(bone))
            .collect()
    })
}

/// FNV-1a's start and its multiplier.
const PRINT_START: u32 = 0x811C_9DC5;
const PRINT_PRIME: u32 = 0x0100_0193;

/// A print of a rig: its shared bone count, then each bone's parent (`u16::MAX` for none), all
/// little-endian, hashed with FNV-1a. Two skeletons of one print take each other's poses.
pub fn print(parents: &[Option<usize>]) -> u32 {
    let mut hash = PRINT_START;
    let mut eat = |byte: u8| {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(PRINT_PRIME);
    };
    for byte in (parents.len() as u32).to_le_bytes() {
        eat(byte);
    }
    for parent in parents {
        let parent = parent.map_or(u16::MAX, |parent| parent as u16);
        for byte in parent.to_le_bytes() {
            eat(byte);
        }
    }
    hash
}

/// Bone `bone`'s turn and place in the pose data: none where the data has no room for them.
///
/// # Safety
/// `map` is the pose data's map and `bone` below the skeleton's bone count.
pub unsafe fn slots(
    frame: u64,
    map: u64,
    bone: usize,
) -> (Option<*mut [f32; 4]>, Option<*mut [f32; 4]>) {
    // SAFETY: the caller's promise; the map's layout above.
    let (place, turn) = unsafe {
        let entry = (map + MAP_ENTRY * bone as u64) as *const u16;
        (entry.read_unaligned(), entry.add(1).read_unaligned())
    };
    let slot = |offset: u16| {
        (offset & NO_ROOM == 0).then(|| (frame + SLOT_UNIT * u64::from(offset)) as *mut [f32; 4])
    };
    (slot(turn), slot(place))
}

/// Whether a slot holds a value.
pub fn is_set(slot: [u32; 4]) -> bool {
    slot[0] != UNSET
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_is_checked() {
        assert!(Shape::new(0x1000, 10, 20).is_some());
        assert!(Shape::new(0, 10, 20).is_none());
        assert!(Shape::new(0x1000, 21, 20).is_none());
        assert!(Shape::new(0x1000, 10, MAX_BONES as u32).is_none());
        let shape = Shape::new(0x1000, 2, 3).unwrap();
        assert_eq!(shape.bones_at(), 0x1000 + 48 * 4);
    }

    #[test]
    fn prints_differ_by_parents_and_count() {
        let rig = [None, Some(0), Some(1)];
        assert_eq!(print(&rig), print(&rig));
        assert_ne!(print(&rig), print(&[None, Some(0), Some(0)]));
        assert_ne!(print(&rig), print(&rig[..2]));
        // FNV-1a of nothing but a zero count.
        assert_eq!(print(&[]), 0x4B95_F515);
    }

    #[test]
    fn slots_follow_the_map_and_skip_bones_without_room() {
        // Bone 0: place at 4 units, turn at 8; bone 1: no room for its turn.
        let map: [u16; 12] = [4, 8, 0, 0, 0, 0, 12, NO_ROOM | 1, 0, 0, 0, 0];
        let frame = 0x1_0000u64;
        // SAFETY: `map` is ours and holds both bones.
        let (turn, place) = unsafe { slots(frame, map.as_ptr() as u64, 0) };
        assert_eq!(turn.map(|p| p as u64), Some(frame + 32));
        assert_eq!(place.map(|p| p as u64), Some(frame + 16));
        // SAFETY: as above.
        let (turn, place) = unsafe { slots(frame, map.as_ptr() as u64, 1) };
        assert!(turn.is_none());
        assert_eq!(place.map(|p| p as u64), Some(frame + 48));
        assert!(!is_set([UNSET; 4]));
        assert!(is_set([0; 4]));
    }

    #[test]
    fn a_bone_reads_from_its_bytes() {
        let mut bytes = [0u8; BONE_BYTES];
        bytes[12..16].copy_from_slice(&1.0f32.to_le_bytes());
        bytes[16..20].copy_from_slice(&2.5f32.to_le_bytes());
        let bone = Bone::from_bytes(&bytes);
        assert_eq!(bone.turn, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(bone.at(), [2.5, 0.0, 0.0]);
    }
}

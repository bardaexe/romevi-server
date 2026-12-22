// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit b442f07e (its pull
// request 1483): `mods/sixm/src/ped_shape.rs` (the title's three functions with their first
// bytes, the part types, the offsets, `Mem`, `part_of`, `store_of`, `Listed`, `matrices`,
// `read_size`, `write_size`, `Live` and their tests). FasterMP's file says the chain to the body
// controls, its addresses and the setter come from Z-ROX (`bodyshape.rs`): credit KLVS and Z-ROX;
// the rest as `controls.rs` says. Changed by the ROME VI contributors, 2026: the functions are
// checked by ROME VI's patterns (`crate::ui::code`) on the build `crate::image` attached, instead
// of the PE stamp; memory is read with the runtime's guarded read; the calls run under the
// game's native lock through `crate::ui::under_native_lock`.

//! Where the game keeps a ped's body controls and its size, for build 1.0.2.1 only
//! ([`crate::image::SUPPORTED_BLAKE3`]). No native reads or sets either: the store of a ped's
//! controls is found the way the title's own code finds it, and a control is set through the
//! title's own setter. The size is in the spare slots of the ped's matrices.

use std::collections::HashMap;

use crate::image::{HEAP, Image};
use crate::ui::code::Code;

use super::controls::same;
use super::hold::Body;

/// A script's reference to an entity (16 bytes, low half first) to the entity.
pub(crate) const FROM_REF: Code = Code {
    name: "shape: entity from reference",
    rva: 0x00C5_1680,
    bytes: "56 48 83 EC 20 E8 46 5C 7E FF 48 85 C0 74 1E 48",
};
/// An entity's id (the u32 at its [`OFF_ID`]) to the object its parts hang on.
pub(crate) const FROM_ID: Code = Code {
    name: "shape: parts from id",
    rva: 0x04D9_FA40,
    bytes: "48 83 EC 28 E8 17 00 00 00 48 85 C0 74 09 48 8B",
};
/// `(store, control, value)`: sets one body control.
pub(crate) const SET_CONTROL: Code = Code {
    name: "shape: set body control",
    rva: 0x04F9_5310,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 58",
};
/// The three functions the shapes call.
pub(crate) const CODES: [&Code; 3] = [&FROM_REF, &FROM_ID, &SET_CONTROL];

/// The part types on the way (a u8 each, in the title): the rig's object, the stores in it, and
/// which store.
pub(crate) const TYPE_RIG: usize = 0x0ABC_3B18;
pub(crate) const TYPE_STORES: usize = 0x099A_9FE8;
pub(crate) const TYPE_STORE: usize = 0x0A95_DF30;
/// An entity's id, and the bits of it that say its kind.
pub(crate) const OFF_ID: usize = 0x9C;
const ID_KIND_MASK: u32 = 0x003E_0000;
const ID_KIND_PED: u32 = 0x0006_0000;
/// A ped's own matrix.
pub(crate) const OFF_MATRIX: usize = 0x40;
/// The type of a body control in a store's list.
pub(crate) const BODY_CONTROL: u32 = 0x2DEE_FADD;
/// Entries of either table of types: what fits before the next field.
pub(crate) const TYPES: u8 = 22;
/// A type's slot that holds no part.
pub(crate) const NO_SLOT: u8 = 0x1E;
/// Bounds that no real list passes.
pub(crate) const MAX_SLOT: u8 = 0x40;
const MAX_LISTED: u32 = 50_000;
/// One entry of a store's list: u32 id, u32 type, u16, u16 place among the values.
pub(crate) const ENTRY: usize = 12;
/// An object's table of slots by type (six a type), and its array of parts.
const SLOTS_AT: usize = 0x18;
const SLOTS_PER_TYPE: usize = 6;
const PARTS_AT: usize = 0xA0;
/// The rig's inner object, the stores' list in their part, a store's index by kind and the
/// stores themselves.
const RIG_INNER_AT: usize = 0x08;
const STORES_LIST_AT: usize = 0x18;
const STORE_INDEX_AT: usize = 0xC0;
const STORES_AT: usize = 0x10;
/// A store's list, its length and its values.
const LIST_AT: usize = 0x20;
const LENGTH_AT: usize = 0x50;
const VALUES_AT: usize = 0x68;
/// The pointers to the matrices the game copies a ped's size back from, and where in them.
const COPY_A_AT: usize = 0x28;
const COPY_B_AT: usize = 0x38;
const COPY_A_FIRST: usize = 0x160;
const COPY_A_SECOND: usize = 0x1E0;
const COPY_B_MATRIX: usize = 0x50;
/// The spare slots of a matrix's second and third rows, where "size - 1" is kept.
const SPARE_SECOND: usize = 7;
const SPARE_THIRD: usize = 11;
/// The matrix's position, by slot.
const POSITION: std::ops::Range<usize> = 12..15;
/// How far a matrix may be from the ped's own to be one of its copies, in metres.
const SAME_PLACE: f32 = 1.0;
/// The most "size - 1" a matrix holds, either way.
const MAX_LESS_ONE: f32 = 0.3;
/// How close two "size - 1" are to count as one.
const SAME_SIZE: f32 = 1e-5;

/// A pointer's bytes, and a float's.
const POINTER: usize = 8;
const VALUE: usize = 4;
/// A matrix: 16 floats.
const MATRIX_BYTES: usize = 16 * VALUE;
/// A store's list starts on a multiple of this.
const ENTRY_ALIGN: usize = 4;

/// The game's memory, as the shapes read and write it.
pub(crate) trait Mem {
    fn read(&self, at: usize, out: &mut [u8]) -> bool;
    fn write(&self, at: usize, bytes: &[u8]) -> bool;
}

fn rd<const N: usize>(mem: &impl Mem, at: usize) -> Option<[u8; N]> {
    at.checked_add(N)?;
    let mut out = [0u8; N];
    mem.read(at, &mut out).then_some(out)
}

fn rd_u8(mem: &impl Mem, at: usize) -> Option<u8> {
    rd::<1>(mem, at).map(|b| b[0])
}

fn rd_u32(mem: &impl Mem, at: usize) -> Option<u32> {
    rd(mem, at).map(u32::from_le_bytes)
}

pub(crate) fn rd_f32(mem: &impl Mem, at: usize) -> Option<f32> {
    rd(mem, at)
        .map(f32::from_le_bytes)
        .filter(|v| v.is_finite())
}

/// A pointer the title could really hold.
fn rd_ptr(mem: &impl Mem, at: usize) -> Option<usize> {
    let p = usize::try_from(rd(mem, at).map(u64::from_le_bytes)?).ok()?;
    HEAP.contains(&(p as u64)).then_some(p)
}

fn rd_matrix(mem: &impl Mem, at: usize) -> Option<[f32; 16]> {
    let bytes = rd::<MATRIX_BYTES>(mem, at)?;
    Some(std::array::from_fn(|i| {
        let value = &bytes[i * VALUE..(i + 1) * VALUE];
        f32::from_le_bytes(value.try_into().expect("four bytes"))
    }))
}

/// The part of type `t` of `object`: its slot out of the table at [`SLOTS_AT`] (six for a type,
/// the first that is one), the part out of the array at [`PARTS_AT`].
fn part_of(mem: &impl Mem, object: usize, t: u8) -> Option<usize> {
    if t >= TYPES {
        return None;
    }
    let slots = rd::<SLOTS_PER_TYPE>(mem, object + SLOTS_AT + t as usize * SLOTS_PER_TYPE)?;
    let slot = slots.into_iter().find(|s| *s != NO_SLOT)?;
    if slot >= MAX_SLOT {
        return None;
    }
    rd_ptr(mem, object + PARTS_AT + slot as usize * POINTER)
}

/// The store of the body controls of the ped whose parts hang on `object`.
pub(crate) fn store_of(mem: &impl Mem, base: usize, object: usize) -> Option<usize> {
    let rig = part_of(mem, object, rd_u8(mem, base + TYPE_RIG)?)?;
    let stores = part_of(
        mem,
        rd_ptr(mem, rig + RIG_INNER_AT)?,
        rd_u8(mem, base + TYPE_STORES)?,
    )?;
    let stores = rd_ptr(mem, stores + STORES_LIST_AT)?;
    let which = rd_u8(mem, base + TYPE_STORE)?;
    let at = rd_u8(mem, stores + STORE_INDEX_AT + which as usize).filter(|i| *i < TYPES)?;
    rd_ptr(mem, stores + STORES_AT + at as usize * POINTER)
}

/// A store's list as last read: where each body control stands in it.
#[derive(Default)]
pub(crate) struct Listed {
    store: usize,
    list: usize,
    len: u32,
    values: usize,
    at: HashMap<u32, u32>,
}

impl Listed {
    /// Follows `store`; its list is read again only when it is another one.
    pub(crate) fn follow(&mut self, mem: &impl Mem, store: usize) -> Option<()> {
        let list = rd_ptr(mem, store + LIST_AT).filter(|p| p % ENTRY_ALIGN == 0)?;
        let len = rd_u32(mem, store + LENGTH_AT).filter(|n| (1..=MAX_LISTED).contains(n))?;
        self.values = rd_ptr(mem, store + VALUES_AT)?;
        if (self.store, self.list, self.len) == (store, list, len) {
            return Some(());
        }
        self.store = 0;
        self.at.clear();
        let mut bytes = vec![0u8; len as usize * ENTRY];
        if !mem.read(list, &mut bytes) {
            return None;
        }
        for (k, e) in bytes.as_chunks::<ENTRY>().0.iter().enumerate() {
            let id = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
            if id != 0 && e[4..8] == BODY_CONTROL.to_le_bytes() {
                self.at.insert(id, k as u32);
            }
        }
        if self.at.is_empty() {
            return None;
        }
        (self.store, self.list, self.len) = (store, list, len);
        Some(())
    }

    /// Where the value of control `id` is. The list's entry is checked each
    /// time.
    pub(crate) fn value_at(&mut self, mem: &impl Mem, id: u32) -> Option<usize> {
        if self.store == 0 {
            return None;
        }
        let k = *self.at.get(&id)? as usize;
        let e = rd::<ENTRY>(mem, self.list + k * ENTRY)?;
        if e[..4] != id.to_le_bytes() || e[4..8] != BODY_CONTROL.to_le_bytes() {
            // Another list at the same place: read again the next time.
            self.store = 0;
            return None;
        }
        Some(self.values + u16::from_le_bytes([e[10], e[11]]) as usize * VALUE)
    }
}

/// The matrices that hold a ped's size: its own, then the three the game
/// copies it back from.
fn matrices(mem: &impl Mem, ped: usize) -> [Option<usize>; 4] {
    let a = rd_ptr(mem, ped + COPY_A_AT);
    let b = rd_ptr(mem, ped + COPY_B_AT);
    [
        Some(ped + OFF_MATRIX),
        a.map(|a| a + COPY_A_FIRST),
        a.map(|a| a + COPY_A_SECOND),
        b.map(|b| b + COPY_B_MATRIX),
    ]
}

pub(crate) fn read_size(mem: &impl Mem, ped: usize) -> Option<f32> {
    Some(1.0 + less_one(&rd_matrix(mem, ped + OFF_MATRIX)?)?)
}

/// Whether the ped's own matrix has `size` now.
pub(crate) fn write_size(mem: &impl Mem, ped: usize, size: f32) -> bool {
    let want = size - 1.0;
    if !want.is_finite() || want.abs() > MAX_LESS_ONE {
        return false;
    }
    let Some(own) = rd_matrix(mem, ped + OFF_MATRIX).filter(|m| less_one(m).is_some()) else {
        return false;
    };
    let mut on = true;
    for (i, at) in matrices(mem, ped).into_iter().enumerate() {
        let Some(at) = at else {
            continue;
        };
        // A copy that is not where the ped is is another thing's.
        let Some(m) = rd_matrix(mem, at).filter(|m| same_place(m, &own)) else {
            continue;
        };
        if less_one(&m).is_none_or(|now| same(now, want, SAME_SIZE)) {
            continue;
        }
        let wrote = mem.write(at + SPARE_SECOND * VALUE, &want.to_le_bytes())
            && mem.write(at + SPARE_THIRD * VALUE, &want.to_le_bytes());
        if i == 0 {
            on = wrote;
        }
    }
    on
}

/// "size - 1" of a matrix: the spare slot of its second and of its third row, equal to each
/// other.
fn less_one(m: &[f32; 16]) -> Option<f32> {
    let ok = m[SPARE_SECOND].is_finite()
        && m[SPARE_SECOND].abs() <= MAX_LESS_ONE
        && (m[SPARE_SECOND] - m[SPARE_THIRD]).abs() <= SAME_SIZE;
    ok.then_some(m[SPARE_SECOND])
}

/// Whether two matrices stand at about one place.
fn same_place(a: &[f32; 16], b: &[f32; 16]) -> bool {
    POSITION
        .into_iter()
        .all(|i| (a[i] - b[i]).abs() <= SAME_PLACE)
}

/// The running game: read with the runtime's guarded read, written with `WriteProcessMemory` on
/// this process, so an unmapped page is a refusal and not a fault.
pub(crate) struct GameMem(pub(crate) &'static Image);

impl Mem for GameMem {
    fn read(&self, at: usize, out: &mut [u8]) -> bool {
        HEAP.contains(&(at as u64)) && self.0.read_into(at as u64, out)
    }

    fn write(&self, at: usize, bytes: &[u8]) -> bool {
        HEAP.contains(&(at as u64)) && os::write(at, bytes)
    }
}

#[cfg(windows)]
mod os {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WriteProcessMemory(
            process: isize,
            at: *mut u8,
            from: *const u8,
            len: usize,
            written: *mut usize,
        ) -> i32;
    }

    /// The pseudo-handle of this process.
    const THIS_PROCESS: isize = -1;

    /// `bytes` to `at` in this process; false when any of it is not writable.
    pub(super) fn write(at: usize, bytes: &[u8]) -> bool {
        let mut put = 0;
        // SAFETY: from our own buffer of exactly this length, into our own process, where a page
        // that cannot be written fails the call.
        let done = unsafe {
            WriteProcessMemory(
                THIS_PROCESS,
                at as *mut u8,
                bytes.as_ptr(),
                bytes.len(),
                &mut put,
            )
        };
        done != 0 && put == bytes.len()
    }
}

#[cfg(not(windows))]
mod os {
    /// Off the game there is nothing to write.
    pub(super) fn write(_at: usize, _bytes: &[u8]) -> bool {
        false
    }
}

/// A script's reference to an entity, as [`FROM_REF`] takes it.
#[repr(C, align(16))]
struct Ref([u64; 2]);

/// A ped of the running game. Used only under the native lock, once [`CODES`] held.
pub(crate) struct Live {
    image: &'static Image,
    of: Ref,
    ped: usize,
    id: u32,
    listed: Listed,
}

impl Live {
    /// The ped a script's reference names, if it is a ped.
    pub(crate) fn open(image: &'static Image, guid: u128) -> Option<Live> {
        if guid == 0 {
            return None;
        }
        let of = Ref([guid as u64, (guid >> 64) as u64]);
        let ped = Self::resolve(image, &of);
        let id = rd_u32(&GameMem(image), ped.checked_add(OFF_ID)?)?;
        (id & ID_KIND_MASK == ID_KIND_PED).then(|| Live {
            image,
            of,
            ped,
            id,
            listed: Listed::default(),
        })
    }

    fn resolve(image: &Image, of: &Ref) -> usize {
        // SAFETY: `CODES` found this function here; it takes a reference of 16 bytes, aligned,
        // and gives null for one that is gone.
        unsafe {
            let resolve: unsafe extern "C" fn(*const Ref) -> usize =
                std::mem::transmute(image.at(FROM_REF.rva) as usize);
            resolve(of)
        }
    }
}

impl Body for Live {
    fn alive(&mut self) -> bool {
        Self::resolve(self.image, &self.of) == self.ped
            && rd_u32(&GameMem(self.image), self.ped + OFF_ID) == Some(self.id)
    }

    fn store(&mut self) -> Option<usize> {
        // SAFETY: as `resolve`; the id was read off a ped that is there.
        let object = unsafe {
            let parts: unsafe extern "C" fn(u32) -> usize =
                std::mem::transmute(self.image.at(FROM_ID.rva) as usize);
            parts(self.id)
        };
        if !HEAP.contains(&(object as u64)) {
            return None;
        }
        let mem = GameMem(self.image);
        let store = store_of(&mem, self.image.base as usize, object)?;
        self.listed.follow(&mem, store)?;
        Some(store)
    }

    fn read(&mut self, id: u32) -> Option<f32> {
        let mem = GameMem(self.image);
        rd_f32(&mem, self.listed.value_at(&mem, id)?)
    }

    fn write(&mut self, id: u32, value: f32) -> bool {
        let mem = GameMem(self.image);
        if !value.is_finite() || self.listed.value_at(&mem, id).is_none() {
            return false;
        }
        // SAFETY: as `resolve`; the store was found in this step and holds this control.
        unsafe {
            let set: unsafe extern "C" fn(usize, u32, f32) =
                std::mem::transmute(self.image.at(SET_CONTROL.rva) as usize);
            set(self.listed.store, id, value);
        }
        true
    }

    fn size(&mut self) -> Option<f32> {
        read_size(&GameMem(self.image), self.ped)
    }

    fn set_size(&mut self, size: f32) -> bool {
        write_size(&GameMem(self.image), self.ped, size)
    }
}

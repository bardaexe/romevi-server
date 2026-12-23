// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The parts of the game's robberies that hold something: its safes and lockboxes, and its cash
//! registers and locked cash drawers.
//!
//! What this build shows (read with a disassembler):
//!
//! - **An object of a robbery** has a part of the robbery system: the pointer at [`PART`] of its
//!   component in the column [`ROBBERY_COLUMN`] (`+0x1B01D0`, `+0x55AA1D`). The part's first
//!   method tells its kind: [`IS_SAFE`] answers for a safe, [`IS_TILL`] for a register or a cash
//!   drawer.
//! - **A register's money** is in the part itself, [`BUNDLES`] of it at [`BUNDLE_COUNT`], each
//!   with its worth and its state (`+0x2E05550` adds up the ones not taken). The game rolls the
//!   bundles by itself when it loads the store and makes them something to take when the
//!   register is broken open, so no program of a robbery has to run for a player to get it.
//! - **It is set** with `_SET_ENTITY_ROBBERY_INFO` ([`TillInfo`]): the native takes a script object
//!   and reads its type's id (`+0x446B829`); for [`TILL_INFO`] it deletes the bundles and rolls
//!   new ones of the worth it is given (`+0x2E055B0`, `+0x1A2A680`), none of a worth of 0. A
//!   register with none is opened and found empty.

use crate::hooks::decode::Memory;
use crate::pools::SLOT_MASK;

/// The components' stores of objects: a pointer to `{u64 base, u64 stride}` by column.
pub const OBJECT_COMPONENT_STORES: u64 = 0xABB_E040;
/// The column of an object's robbery component (`+0x1B01F2`), and its part in the component.
pub const ROBBERY_COLUMN: u32 = 0x11;
pub const PART: u64 = 0x10;
/// Methods of the parts: "is this a safe" and "is this a register".
pub const IS_SAFE: u64 = 0x190_FFF0;
pub const IS_TILL: u64 = 0x104_28B0;

/// A register's bundles: how many, the most it has room for, and each one's fields.
pub const BUNDLE_COUNT: u64 = 0xE4;
pub const BUNDLES: u32 = 8;
const FIRST_BUNDLE: u64 = 0xE8;
const BUNDLE_BYTES: u64 = 0x28;
const WORTH: u64 = 0x04;
const STATE: u64 = 0x0C;
/// The states from here on are of bundles taken or lost.
const GONE: u32 = 3;

/// The id of the type `_SET_ENTITY_ROBBERY_INFO` takes for a register.
pub const TILL_INFO: u32 = 0x4DA0_B18B;

/// The game's cash registers (`prop_am_till_...`), by model key. The self-service ones are no
/// part of a robbery and hold nothing.
pub const TILLS: [u64; 6] = [
    0x6A54_FCE6_354A_2F0D, // 01a
    0x2D01_ACA2_B83E_C5A9, // 01b
    0xF617_2733_49FC_8CD9, // 02a
    0x7BA3_7DEC_1485_C5B0, // 02b
    0x2F2F_FA11_161E_D137, // 03a
    0x4306_C639_8CC9_A8B8, // 04a
];
/// The locked drawers cash is kept in (`prop_am_rob_drawers_secure_...`).
pub const DRAWERS: [u64; 2] = [
    0x9294_62B0_2E2B_6545, // 01a
    0xE959_9BAD_F468_5266, // 01b
];
/// The game's lockboxes (`prop_am_rob_lockbox_...`), safes to the robbery system.
pub const LOCKBOXES: [u64; 8] = [
    0x65A7_25D7_5A60_0A83, // 01a
    0x8CFB_053E_C9F6_4948, // 01b
    0xF8B5_15B7_D206_3969, // 02a
    0xDD67_B85D_5B97_3470, // 03a
    0x1BEE_D6BA_C032_3AC3, // 03b
    0x6CD6_4856_D4EA_DB19, // 03c
    0xD929_53A0_63BC_E171, // yacht_01a
    0xD1F7_81C3_A582_15FB, // yacht_01b
];

/// What a register holds: the worth of what is left in it, and in how many bundles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Money {
    pub worth: u32,
    pub bundles: u32,
}

/// An object's part of a robbery, when it holds something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Safe,
    Till(Money),
}

/// The robbery components of the image at `base`: the indices' columns, the indices, and the
/// column's own store.
#[derive(Clone, Copy, Debug)]
pub(super) struct Parts {
    columns: u32,
    indices: u64,
    first: u64,
    stride: u64,
    base: u64,
}

impl Parts {
    /// The column of the components `(columns, indices)`; none when the table has none.
    pub(super) fn of(memory: &impl Memory, base: u64, components: (u32, u64)) -> Option<Self> {
        let (columns, indices) = components;
        let stores = memory.u64(base + OBJECT_COMPONENT_STORES)?;
        let store = stores + u64::from(ROBBERY_COLUMN) * crate::pools::component::STORE_BYTES;
        Some(Self {
            columns,
            indices,
            first: memory.u64(store)?,
            stride: memory.u64(store + crate::pools::component::STORE_STRIDE)?,
            base,
        })
    }

    /// The part of the object with the pool handle `handle`, when the game has given it one.
    pub(super) fn part(&self, memory: &impl Memory, handle: u32) -> Option<Part> {
        let cell =
            u64::from(handle & SLOT_MASK) * u64::from(self.columns) + u64::from(ROBBERY_COLUMN);
        let index = u16::from_le_bytes(memory.bytes::<2>(self.indices + cell * 2)?);
        if index == crate::pools::component::NO_INDEX {
            return None;
        }
        let component = self.first + u64::from(index) * self.stride;
        let part = memory.u64(component + PART).filter(|part| *part != 0)?;
        let is_kind = memory.u64(memory.u64(part)?)?;
        if is_kind == self.base + IS_SAFE {
            Some(Part::Safe)
        } else if is_kind == self.base + IS_TILL {
            Some(Part::Till(money(memory, part)?))
        } else {
            None
        }
    }
}

/// What is left in the register `part`.
fn money(memory: &impl Memory, part: u64) -> Option<Money> {
    let count = memory.u32(part + BUNDLE_COUNT)?;
    if count > BUNDLES {
        return None;
    }
    let mut left = Money::default();
    for index in 0..u64::from(count) {
        let bundle = part + FIRST_BUNDLE + index * BUNDLE_BYTES;
        if memory.u32(bundle + STATE)? < GONE {
            left.worth = left.worth.saturating_add(memory.u32(bundle + WORTH)?);
            left.bundles += 1;
        }
    }
    Some(left)
}

/// Where the native reads the type's id, in the type.
const TYPE_ID: usize = 0x18;
/// Fields of the script object: its type first, then the worth of all bundles and how many they
/// are. The bytes after them stay 0: at `+0x1C`, "leave the bundles as they are".
const INFO_WORTH: usize = 0x08;
const INFO_BUNDLES: usize = 0x18;
const INFO_BYTES: usize = 0x20;

/// The script object `_SET_ENTITY_ROBBERY_INFO` takes to give a register its money, and the type
/// it names, in one buffer. Its address ([`TillInfo::address`]) is the native's third cell.
#[repr(C, align(8))]
pub struct TillInfo {
    object: [u8; INFO_BYTES],
    kind: [u8; TYPE_ID + size_of::<u32>()],
}

impl TillInfo {
    /// A register that holds `money`.
    pub fn new(money: Money) -> Self {
        let mut info = Self {
            object: [0; INFO_BYTES],
            kind: [0; TYPE_ID + size_of::<u32>()],
        };
        info.kind[TYPE_ID..].copy_from_slice(&TILL_INFO.to_le_bytes());
        info.object[INFO_WORTH..INFO_WORTH + 4].copy_from_slice(&money.worth.to_le_bytes());
        info.object[INFO_BUNDLES..INFO_BUNDLES + 4].copy_from_slice(&money.bundles.to_le_bytes());
        info
    }

    /// The object's address, for the native's pointer cell. It stays valid while this lives and
    /// does not move.
    pub fn address(&mut self) -> u64 {
        let kind = self.kind.as_ptr() as u64;
        self.object[..size_of::<u64>()].copy_from_slice(&kind.to_le_bytes());
        self.object.as_mut_ptr() as u64
    }
}

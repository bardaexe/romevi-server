// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One vehicle's tyre grip, changed beside its power.
//!
//! What this build shows (offsets from the image base, read with a disassembler; nothing run):
//! a vehicle's performance component ([`COMPONENT`]) sums seven changes to how it drives from its
//! nitrous and other effects and, at `+0xB8`, a script's own seven, which
//! `SET_VEHICLE_CHEAT_POWER_INCREASE` writes whole (`+0x10488A0`): the first is the power, the
//! others 0. The wheels' step takes the fifth (`+0x3D6F87F`, `+0x52995BA`) as a change of how wet
//! and worn the tyres are (`+0x3839AD1`): above 0 it takes that share of it away, below 0 it goes
//! that far on towards the worst. So the fifth is written here, right after that native.
//!
//! What it feels like still needs checking in the game.

use crate::hooks::decode::Memory;
use crate::image::Image;
use crate::ui::code::{Code, all_hold};

/// The component of a vehicle's handle, `fn(u32 handle)`: its tables are read here instead.
pub const COMPONENT: Code = Code {
    name: "vehicles: the component of what changes how one drives",
    rva: 0x4EC_2D10,
    bytes: "89 C8 25 00 00 3E 00 3D 00 00 04 00",
};
/// What writes a script's seven changes, and the wheels' step that takes the fifth.
pub const WRITE: Code = Code {
    name: "vehicles: a script's changes to how one drives",
    rva: 0x104_88A0,
    bytes: "C5 FC 10 02 C5 FC 11 41 40 C6 41 61 01",
};
pub const WHEEL: Code = Code {
    name: "vehicles: the wheels' share of those changes",
    rva: 0x529_95BA,
    bytes: "C5 FA 10 57 10",
};
const CODES: [&Code; 3] = [&COMPONENT, &WRITE, &WHEEL];

/// The components' tables: how many columns a vehicle has (u32), the index of each vehicle and
/// column (u16), and the columns' stores.
const COLUMNS: u64 = 0xABB_DFE4;
const INDEXES: u64 = 0xABB_DFF0;
const STORES: u64 = 0xABB_E000;
/// This component's column, and where its store's first component and their size are.
const COLUMN: u64 = 0xC;
const FIRST: u64 = 0xC0;
const STRIDE: u64 = 0xC8;
/// A vehicle's slot in its handle, and the index that is none.
const SLOT: u32 = 0x1_FFFF;
const NO_INDEX: u16 = 0xFFFF;
/// A script's changes in the component, and the fifth of them.
const SCRIPTED: u64 = 0xB8;
const FIFTH: u64 = 0x10;

/// Whether this game has the code as read: each is checked and logged once.
pub fn supported(image: &Image) -> bool {
    static SUPPORTED_GRIP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SUPPORTED_GRIP.get_or_init(|| all_hold(image, &CODES))
}

/// Where the fifth change of the vehicle with this pool handle is.
fn place(memory: &impl Memory, base: u64, handle: u32) -> Option<u64> {
    let columns = u64::from(memory.u32(base + COLUMNS)?);
    let entry = u64::from(handle & SLOT) * columns + COLUMN;
    let index = u16::from_le_bytes(memory.bytes(memory.u64(base + INDEXES)? + entry * 2)?);
    if index == NO_INDEX {
        return None;
    }
    let store = memory.u64(base + STORES)?;
    let component = memory.u64(store + FIRST)? + u64::from(index) * memory.u64(store + STRIDE)?;
    Some(component + SCRIPTED + FIFTH)
}

/// Set the grip of the vehicle whose script value is `vehicle`: from -1 (the tyres at their worst)
/// over 0 (as they are) to 1 (never wet or worn). False when the vehicle has no such component.
///
/// # Safety
/// Only where [`supported`] held for `image`, on the game's main thread inside the framework's
/// script scope, with `vehicle` a vehicle's value, right after
/// `SET_VEHICLE_CHEAT_POWER_INCREASE` for it.
pub unsafe fn set(image: &Image, vehicle: u128, grip: f32) -> bool {
    // SAFETY: the caller's promise.
    let Some(address) = (unsafe { crate::hooks::entity_address(image, vehicle) }) else {
        return false;
    };
    let Some(at) = image
        .u32(address + crate::pools::field::HANDLE)
        .and_then(|handle| place(image, image.base, handle))
        .filter(|at| image.f32(*at).is_some_and(f32::is_finite))
    else {
        return false;
    };
    // SAFETY: `at` is a float of the live vehicle's own component, read just now; the game writes
    // it on this thread too.
    unsafe { (at as *mut f32).write_unaligned(grip) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::decode::tests::Blocks;

    #[test]
    fn a_vehicle_s_change_is_found_by_its_handle() {
        const HEAP: u64 = 0x2_0000_0000;
        let mut m = Blocks::default();
        m.block(COLUMNS, 0x40);
        m.put(COLUMNS, &20u32.to_le_bytes());
        m.put(INDEXES, &HEAP.to_le_bytes());
        m.put(STORES, &(HEAP + 0x1000).to_le_bytes());
        m.block(HEAP, 0x200);
        m.block(HEAP + 0x1000, 0x100);
        m.put(HEAP + 0x1000 + FIRST, &(HEAP + 0x4000).to_le_bytes());
        m.put(HEAP + 0x1000 + STRIDE, &0x200u64.to_le_bytes());
        // Vehicle 2 has the store's fourth component, vehicle 3 none.
        m.put(HEAP + (2 * 20 + COLUMN) * 2, &3u16.to_le_bytes());
        m.put(HEAP + (3 * 20 + COLUMN) * 2, &NO_INDEX.to_le_bytes());
        let kind = 2 << 17;
        let found = HEAP + 0x4000 + 3 * 0x200 + 0xC8;
        assert_eq!(place(&m, 0, kind | 2), Some(found));
        assert_eq!(place(&m, 0, kind | 3), None);
    }

    #[test]
    fn the_codes_are_patterns() {
        for code in CODES {
            assert!(
                !crate::ui::code::runs(code.bytes).is_empty(),
                "{}",
                code.name
            );
        }
    }
}

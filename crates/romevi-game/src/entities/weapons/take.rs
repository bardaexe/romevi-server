// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One weapon taken out of a ped's inventory by its weapon key, as
//! `_REMOVE_WEAPON_FROM_PED_BY_GUID` takes one by its inventory id. No native finds the id of a
//! weapon by its key, so the game's own lookup is called for it.
//!
//! What this build shows (game build 1.0.2.1; offsets from the image base, read with a
//! disassembler, nothing run):
//!
//! - **The weapon is found by [`FIND`]** (`fn(ped object, weapon key) -> item`, 0 for none): what
//!   `HAS_PED_GOT_WEAPON` answers by (`+0x1AEE7DD`, through a jump) and what
//!   `SET_CURRENT_PED_WEAPON` puts in hand (`+0x4AA2E85`).
//! - **An item keeps its id in 16 bytes at [`ITEM_ID`]**: `INVENTORY_GET_GUID_FROM_ITEMID`
//!   gives them to a script (`+0x3EA8226`).
//! - **The native's worker (`+0x4AA4F90`)** turns the ped into its object, takes the inventory of
//!   the object's handle ([`INVENTORY`]) and calls [`REMOVE`] with a transaction id to fill, the
//!   item's id, a count of 1 and the reason. The transaction id starts as the game's "none"
//!   ([`NO_TRANSACTION`]) and stays it when the game refused.
//!
//! The game carries the removal out a moment later, on its own time: ask [`FIND`] again to know.
//! That the weapon leaves the hand and the wheel still needs checking in the game.

use std::ffi::c_void;
use std::sync::OnceLock;

use crate::image::{Image, LOWEST_ADDRESS};
use crate::ui::code::{Code, all_hold};

/// A ped's item of a weapon key: `fn(ped object, u32 weapon) -> item`, 0 when it has none.
pub const FIND: Code = Code {
    name: "weapons: a ped's weapon by its key",
    rva: 0x1AE_EA70,
    bytes: "56 57 48 83 EC 38 8B 89 9C 00 00 00 89 D6 E8",
};
/// The inventory of a pool handle: `fn(u32 handle) -> inventory`, 0 when it has none.
pub const INVENTORY: Code = Code {
    name: "weapons: a ped's inventory by its handle",
    rva: 0x4D_D470,
    bytes: "48 83 EC 28 E8 17 00 00 00 48 85 C0 74 09 48 8B 40 18",
};
/// Items taken out through a transaction: `fn(inventory, *u32 transaction, *item id, u32 count,
/// u32 reason)`.
pub const REMOVE: Code = Code {
    name: "weapons: an item taken out",
    rva: 0x114_A4C0,
    bytes: "41 56 56 57 53 48 83 EC 58 48 89 CF 48 8B 49 10",
};
/// The native's worker, not called: its bytes vouch for how the three are used.
pub const WORKER: Code = Code {
    name: "weapons: the by-id removal's worker",
    rva: 0x4AA_4F90,
    bytes: "41 56 56 57 53 48 83 EC 58 48 8B 01 48 8B 49 08 8B 35",
};
/// A `u32` in the title's data: the transaction id that says "not booked" (`+0x4AA4FA0`).
pub const NO_TRANSACTION: u64 = 0x0AB3_CD80;
/// Where an item keeps its id, and the bytes of one.
pub const ITEM_ID: u64 = 0x20;
pub const ITEM_ID_BYTES: usize = 16;
/// Where a ped's object keeps its pool handle (`+0x4AA4FEB`).
const HANDLE: u64 = 0x9C;
/// The reason the game's weapon gives are booked under, `joaat("Default")`.
const REASON: u32 = 0xE4DF_46D5;
/// One weapon.
const ONE: u32 = 1;

/// Everything called or relied on.
const CODES: [&Code; 4] = [&FIND, &INVENTORY, &REMOVE, &WORKER];

/// Whether this game has the functions as read: each is checked and logged once.
pub fn supported(image: &Image) -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| all_hold(image, &CODES))
}

/// What came of [`take`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The ped has no such weapon.
    None,
    /// The game booked the removal and carries it out in a moment.
    Asked,
    /// The game did not book it.
    Refused,
}

/// An item id, 16-aligned as the game's own worker has it.
#[repr(C, align(16))]
struct ItemId([u8; ITEM_ID_BYTES]);

/// One call into the title.
#[repr(C)]
struct Call {
    lock: u64,
    acquire: u64,
    release: u64,
    find: u64,
    inventory: u64,
    remove: u64,
    ped: u64,
    weapon: u32,
    none: u32,
    taken: Taken,
}

unsafe extern "C" fn run(argument: *mut c_void) {
    // SAFETY: `argument` is a `Call` on `take`'s stack, its functions the title's own, whose
    // entry bytes were checked, called as the title's natives call them, under its lock; `ped` is
    // a live ped's object, looked up in the same frame.
    unsafe {
        let call = &mut *argument.cast::<Call>();
        let acquire: unsafe extern "C" fn(u64) = std::mem::transmute(call.acquire as usize);
        let release: unsafe extern "C" fn(u64) = std::mem::transmute(call.release as usize);
        acquire(call.lock);
        call.taken = remove(call);
        release(call.lock);
    }
}

/// The weapon found and handed to the game's removal.
///
/// # Safety
/// From [`run`], under the lock.
unsafe fn remove(call: &Call) -> Taken {
    // SAFETY: the caller's promise; the item is used in the same hold of the lock.
    unsafe {
        let find: unsafe extern "C" fn(u64, u32) -> u64 = std::mem::transmute(call.find as usize);
        let inventory: unsafe extern "C" fn(u32) -> u64 =
            std::mem::transmute(call.inventory as usize);
        let remove: unsafe extern "C" fn(u64, *mut u32, *const ItemId, u32, u32) =
            std::mem::transmute(call.remove as usize);
        let item = find(call.ped, call.weapon);
        if item < LOWEST_ADDRESS {
            return Taken::None;
        }
        let held = inventory(((call.ped + HANDLE) as *const u32).read_unaligned());
        if held < LOWEST_ADDRESS {
            return Taken::Refused;
        }
        let id = ItemId(((item + ITEM_ID) as *const [u8; ITEM_ID_BYTES]).read_unaligned());
        let mut transaction = call.none;
        remove(held, &raw mut transaction, &raw const id, ONE, REASON);
        if transaction == call.none {
            Taken::Refused
        } else {
            Taken::Asked
        }
    }
}

/// Ask the game to take one `weapon` (a `WEAPONSPEC_` key) from the ped whose script value is
/// `ped`. [`Taken::None`] too when the value names nothing any more.
///
/// # Safety
/// Only where [`supported`] held for `image`, on the game's main thread inside the framework's
/// script scope, with `ped` a ped's value.
pub unsafe fn take(image: &Image, ped: u128, weapon: u32) -> Taken {
    // SAFETY: the caller's promise.
    let Some(ped) = (unsafe { crate::hooks::values::entity_address(image, ped) }) else {
        return Taken::None;
    };
    let Some(none) = image.read_u32(image.at(NO_TRANSACTION)) else {
        return Taken::Refused;
    };
    let mut call = Call {
        lock: image.at(crate::lock::SCRIPT_LOCK),
        acquire: image.at(crate::lock::ACQUIRE),
        release: image.at(crate::lock::RELEASE),
        find: image.at(FIND.rva),
        inventory: image.at(INVENTORY.rva),
        remove: image.at(REMOVE.rva),
        ped,
        weapon,
        none,
        taken: Taken::Refused,
    };
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; `call` lives on this frame through the call. A fault ends
    // the call through the guard, and then the game: it faulted holding the native lock.
    if let Err(fault) = unsafe { crate::guard::call(run, (&raw mut call).cast()) } {
        crate::natives::fault_checked(image, None, before, fault);
        return Taken::Refused;
    }
    call.taken
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::code::{length, runs};

    #[test]
    fn every_function_has_enough_bytes_to_vouch_for_it() {
        /// Fewer bytes than this may be found at another function's start.
        const ENOUGH: usize = 12;
        for code in CODES {
            assert!(!runs(code.bytes).is_empty(), "{}", code.name);
            assert!(length(code.bytes) >= ENOUGH, "{}", code.name);
        }
        assert_eq!(std::mem::align_of::<ItemId>(), ITEM_ID_BYTES);
    }
}

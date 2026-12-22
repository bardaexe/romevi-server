// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A movie the game's store already loaded, found by name: for the development probe's test of a
//! built-in shell movie alone (G6), never for resources.
//!
//! The manager keeps its movie requests in an array sorted by the name's hash (`+0x59DD40`
//! searches it): 0x18 bytes each, the hash, then the shared request record. The record's store
//! slot comes from [`super::REQUEST_SLOT`]; the store's pool entry of that slot holds the loaded
//! definition. All of it was read in the dump: `hud`, `minimap`, `phone`, `generic_movie`,
//! `input_icons`, `map_scripted_movie`, `blip` and `gfxfontlib_efigs` were there.

use super::movie::{Definition, Failure};
use super::{Engine, guarded};

/// The manager's request array (a pointer), its count (u16), and an entry's size and record.
const REQUESTS: u64 = 0x60;
const REQUEST_COUNT: u64 = 0x68;
const REQUEST_BYTES: u64 = 0x18;
const REQUEST_RECORD: u64 = 0x08;
/// The store's pool: its entries (a pointer), an entry's size (u32, [`ENTRY_BYTES`]), how many
/// there are (u32), and the bits of the ones in use (a pointer).
const POOL_ENTRIES: u64 = 0x38;
const POOL_ENTRY_SIZE: u64 = 0x40;
const POOL_CAPACITY: u64 = 0x44;
const POOL_USED: u64 = 0x60;
pub const ENTRY_BYTES: u32 = 0x120;
/// An entry's loaded definition.
const ENTRY_DEFINITION: u64 = 0x08;
/// The slot's bits in what [`super::REQUEST_SLOT`] writes; all set is no slot.
const SLOT_BITS: u32 = 0x3F_FFFF;
/// The most requests read.
const MOST_REQUESTS: u64 = 1024;

/// The game's name hash (one-at-a-time over the lower-cased name).
pub fn joaat(name: &str) -> u32 {
    let mut hash: u32 = 0;
    for byte in name.bytes().map(|byte| byte.to_ascii_lowercase()) {
        hash = hash.wrapping_add(u32::from(byte));
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

/// The request record of the movie named `name`, if the manager has one.
fn record(engine: &Engine, manager: u64, name: &str) -> Option<u64> {
    let image = engine.image;
    let array = image.read_u64(manager + REQUESTS)?;
    let count = image
        .read::<2>(manager + REQUEST_COUNT)
        .map(u16::from_le_bytes)?;
    let wanted = joaat(name);
    (0..u64::from(count).min(MOST_REQUESTS)).find_map(|index| {
        let entry = array + index * REQUEST_BYTES;
        (image.read_u32(entry)? == wanted)
            .then(|| image.read_u64(entry + REQUEST_RECORD))
            .flatten()
            .filter(|record| *record != 0)
    })
}

/// The definition the store loaded for `slot`, if it is in use and loaded.
fn loaded(engine: &Engine, slot: u32) -> Option<u64> {
    let image = engine.image;
    let store = engine.at(super::STORE);
    let entries = image.read_u64(store + POOL_ENTRIES)?;
    let size = image.read_u32(store + POOL_ENTRY_SIZE)?;
    let capacity = image.read_u32(store + POOL_CAPACITY)?;
    let used = image.read_u64(store + POOL_USED)?;
    if size != ENTRY_BYTES || slot >= capacity {
        return None;
    }
    let bits = image.read::<1>(used + u64::from(slot / u8::BITS))?[0];
    if bits & (1 << (slot % u8::BITS)) == 0 {
        return None;
    }
    let entry = entries + u64::from(slot) * u64::from(ENTRY_BYTES);
    image
        .read_u64(entry + ENTRY_DEFINITION)
        .filter(|definition| *definition != 0)
}

/// A reference of ours to the definition of the built-in movie `name` (`hud`, `generic_movie`,
/// ...), when the game has it loaded now.
///
/// # Safety
/// On the framework's thread; the manager is up.
pub unsafe fn definition(engine: &Engine, name: &str) -> Result<Definition, Failure> {
    let manager = engine
        .image
        .read_u64(engine.at(super::MANAGER))
        .filter(|manager| *manager != 0)
        .ok_or(Failure::NoManager)?;
    let record = record(engine, manager, name).ok_or(Failure::NotLoaded)?;
    let slot_of = engine.at(super::REQUEST_SLOT.rva);
    let mut slot = SLOT_BITS;
    // SAFETY: the checked function on a live request record of the manager's.
    unsafe {
        guarded(&mut || {
            let slot_of: unsafe extern "C" fn(u64, *mut u32) =
                std::mem::transmute(slot_of as usize);
            slot_of(record, &mut slot);
        })
    }?;
    let slot = slot & SLOT_BITS;
    if slot == SLOT_BITS {
        return Err(Failure::NotLoaded);
    }
    let address = loaded(engine, slot).ok_or(Failure::NotLoaded)?;
    // SAFETY: a live definition the store holds.
    unsafe { Definition::add_ref(engine, address) }
}

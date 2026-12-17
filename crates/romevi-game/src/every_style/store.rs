// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! The game's kit store, read and written for [`super::fit`]: ExtendedShops' `build_index_into`
//! and `kit_record` (`src/fit/body_fit.cpp`), with the layout its notes give for build 1.0.2.1
//! (`docs/modding-notes.md`, "Items, kits and previews"): a pointer to the stores, 0x30 bytes a
//! store; store 0 (the one the game dresses from) has its records (0x58 bytes each) and a table of
//! groups of 16 slots (16 control bytes, then 12 bytes a slot: kit, record index, one more).
//! Every read goes through the runtime's guarded read; a write only to memory that takes it.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use super::fit::{Fitted, Fitter, Person, Record, Store, Words};
use super::kits::Body;
use crate::image::Image;

/// Where the pointer to the kit stores is (ExtendedShops `kKitStoresRva`).
const KIT_STORES: u64 = 0xAB5_66C0;
/// In a store: its records, its count of slot groups and its groups.
const STORE_RECORDS: u64 = 0x10;
const STORE_GROUPS: u64 = 0x18;
const STORE_CONTROL: u64 = 0x20;
/// A group: 16 control bytes, then 16 slots of 12 bytes (kit, record index, one more word).
const GROUP_BYTES: usize = 0xD0;
const GROUP_SLOTS: usize = 16;
const SLOTS_START: usize = 0x10;
const SLOT_BYTES: usize = 12;
const SLOT_INDEX: usize = 4;
/// A control byte with this bit set marks an empty slot.
const EMPTY: u8 = 0x80;
/// More groups than this is no table of kits.
const MOST_GROUPS: u32 = 1 << 20;
/// The most read in one guarded read.
const MOST_READ: usize = 1 << 20;
/// A record: its size, its base kit, its part count and its parts.
const RECORD_BYTES: u64 = 0x58;
const RECORD_BASE: u64 = 4;
const RECORD_COUNT: u64 = 8;
const RECORD_PARTS: u64 = 0x10;
/// A part: its size, and where its four words start.
const PART_BYTES: u64 = 184;
const PART_WORDS: u64 = 8;
/// The bytes of four words.
const WORDS_BYTES: usize = 32;
/// The most parts a record is read for.
const MOST_PARTS: u32 = 16;

/// The kit store of this call: its index, read the first time a record is looked up (giving
/// parts back needs none).
struct InGame<'a> {
    image: &'a Image,
    index: Option<HashMap<u32, u64>>,
}

impl<'a> InGame<'a> {
    fn new(image: &'a Image) -> Self {
        Self { image, index: None }
    }
}

/// Every kit of store 0 and where its record is; `None` when the store cannot be read.
fn index(image: &Image) -> Option<HashMap<u32, u64>> {
    let stores = image.read_u64(image.at(KIT_STORES)).filter(|&at| at != 0)?;
    let records = image.read_u64(stores + STORE_RECORDS)?;
    let groups = image.read_u32(stores + STORE_GROUPS)?;
    let control = image.read_u64(stores + STORE_CONTROL)?;
    if groups == 0 || groups > MOST_GROUPS || records == 0 || control == 0 {
        return None;
    }
    let mut out = HashMap::new();
    let per_read = MOST_READ / GROUP_BYTES;
    let mut group = 0usize;
    while group < groups as usize {
        let count = per_read.min(groups as usize - group);
        let mut bytes = vec![0u8; count * GROUP_BYTES];
        if !image.read_into(control + (group * GROUP_BYTES) as u64, &mut bytes) {
            return None;
        }
        for one in bytes.as_chunks::<GROUP_BYTES>().0 {
            for (slot, control) in one[..GROUP_SLOTS].iter().enumerate() {
                if control & EMPTY != 0 {
                    continue;
                }
                let at = SLOTS_START + slot * SLOT_BYTES;
                let kit = u32::from_le_bytes(one[at..at + 4].try_into().ok()?);
                let place = at + SLOT_INDEX;
                let record = u32::from_le_bytes(one[place..place + 4].try_into().ok()?);
                out.insert(kit, records + u64::from(record) * RECORD_BYTES);
            }
        }
        group += count;
    }
    Some(out)
}

impl Store for InGame<'_> {
    fn record(&mut self, kit: u32) -> Option<Record> {
        let image = self.image;
        let at = *self
            .index
            .get_or_insert_with(|| index(image).unwrap_or_default())
            .get(&kit)?;
        let base = self.image.read_u32(at + RECORD_BASE)?;
        let count = self.image.read_u32(at + RECORD_COUNT)?.min(MOST_PARTS);
        let parts = self.image.read_u64(at + RECORD_PARTS)?;
        if parts == 0 {
            return Some(Record {
                base,
                parts: Vec::new(),
            });
        }
        let parts = (0..u64::from(count))
            .map(|part| parts + part * PART_BYTES + PART_WORDS)
            .collect();
        Some(Record { base, parts })
    }

    fn words(&mut self, at: u64) -> Option<Words> {
        let bytes = self.image.read::<WORDS_BYTES>(at)?;
        let mut words = [0u64; 4];
        for (word, chunk) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *word = u64::from_le_bytes(*chunk);
        }
        Some(words)
    }

    fn write(&mut self, at: u64, words: Words) -> bool {
        let last = at + WORDS_BYTES as u64 - 1;
        if !crate::memory::writable(at) || !crate::memory::writable(last) {
            return false;
        }
        // SAFETY: 32 bytes of committed memory the game may write (checked above), a part's
        // words in the kit store; written on the script thread, under the native lock.
        unsafe {
            for (index, word) in words.iter().enumerate() {
                (at as *mut u64).add(index).write_unaligned(*word);
            }
        }
        true
    }
}

/// Who wears what, for the whole game.
static FITTER: LazyLock<Mutex<Fitter>> = LazyLock::new(Mutex::default);

fn fitter() -> std::sync::MutexGuard<'static, Fitter> {
    FITTER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Run `work` on the kit store under the script native lock.
///
/// # Safety
/// On the framework's script thread, inside its scope.
unsafe fn with_store(image: &Image, what: &'static str, work: impl FnOnce(&mut InGame)) {
    let mut work = Some(work);
    let mut body = || {
        let mut store = InGame::new(image);
        if let Some(work) = work.take() {
            work(&mut store);
        }
    };
    // SAFETY: the caller's promise; the body only reads and writes the kit store.
    unsafe { crate::ui::under_native_lock(image, what, &mut body) };
}

/// `person`, of `body`, wears `kits` now: each fitted to the body ([`Fitter::wear`]).
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn wear(image: &Image, person: Person, body: Body, kits: &[u32]) -> Fitted {
    let mut out = Fitted::default();
    // SAFETY: the caller's promise.
    unsafe {
        with_store(image, "fitting styles to a body", |store| {
            out = fitter().wear(store, person, body, kits);
        });
    }
    out
}

/// `person` wears none of the kits any more ([`Fitter::release`]).
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn release(image: &Image, person: Person) {
    // SAFETY: the caller's promise.
    unsafe {
        with_store(image, "giving styles their own fit back", |store| {
            fitter().release(store, person);
        });
    }
}

/// Every kit gets its own parts back ([`Fitter::release_all`]).
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn release_all(image: &Image) {
    // SAFETY: the caller's promise.
    unsafe {
        with_store(image, "giving every style its own fit back", |store| {
            fitter().release_all(store);
        });
    }
}

/// The people who wear a fitted kit.
pub fn people() -> Vec<Person> {
    fitter().people().into_iter().collect()
}

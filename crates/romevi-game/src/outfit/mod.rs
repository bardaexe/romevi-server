// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions ported from GotTwoApples (https://github.com/TideOPL/GotTwoApples), mp/src/sync/players/looks.rs and crates/gottwoapples-game/src/ped/looks.rs, by TideOPL, GPL-3.0-or-later.

//! Dressing a ped in pieces (MetaPed wardrobe items) with the game's own functions: what a ped
//! is drawn in, taking its clothes off by category, and putting one piece on. None of these has
//! a native, so this works on the one build the addresses were read from and does nothing on
//! another: every function is checked against its first bytes ([`supported`]) before its first
//! call, and the answer is written to `framework.log` once.
//!
//! Ported from SixM (`mods/sixm/src/outfit.rs`, `outfit_variants.rs`, `outfit_strip.rs`,
//! `outfit_queue.rs`; GPL-3.0-or-later, commit `8bb87d7b`), adapted for ROME VI in December
//! 2026: the reads go through [`Image`]'s guarded read and the calls run under the script native
//! lock inside the guard, as [`crate::ui`] calls the title. SixM has `outfit.rs` from
//! GotTwoApples by TideOPL (the line above). The removal routine follows Kerosene's MetaPed
//! research (MIT; `strip`). Every function here runs on the framework's script thread, inside
//! its scope.

pub mod queue;
pub mod strip;

pub use queue::{
    APPLY_COOLDOWN_TICKS, ApplyOutcome, ApplyStep, EnqueueResult, Guid, LANDING_TICKS,
    MAX_LOOKS_ITEMS, MAX_PENDING_GLOBAL, MAX_PENDING_PER_PED, MetaPedItemQueue, MetaPedOps, Source,
};
pub use strip::{Stripped, comes_off, plan};

use std::sync::OnceLock;

use crate::image::Image;
use crate::ui::code::{Code, all_hold};

/// A ped's object from its 16-byte value: `fn(*const value) -> object` (SixM `PED_OBJECT`).
pub const PED_OBJECT: Code = Code {
    name: "a ped's object by its value",
    rva: 0x526_E340,
    bytes: "56 48 83 EC 20 E8 86 8F",
};

/// Fills the 12-byte description of an item: `fn(out, item, context, variant)` (SixM
/// `DESCRIBE`).
pub const DESCRIBE: Code = Code {
    name: "an item's description",
    rva: 0x1A6_7930,
    bytes: "56 57 55 53 48 83 EC 28",
};

/// Asks the game to put described items on a ped: `fn(out, object, count, descriptions, 0,
/// list)`, as the title's own mask code calls it (SixM `PUT_ON`).
pub const PUT_ON: Code = Code {
    name: "putting an item on a ped",
    rva: 0x279_7AE0,
    bytes: "56 57 48 81 EC 98 00 00",
};

/// A ped's appearance from its handle: `fn(handle) -> appearance` (SixM `APPEARANCE`).
pub const APPEARANCE: Code = Code {
    name: "a ped's appearance by its handle",
    rva: 0x50A_16E0,
    bytes: "89 C8 25 00 00 3E 00 3D",
};

/// The wardrobe context of a model's data: `fn(data) -> context` (SixM `CONTEXT`).
pub const CONTEXT: Code = Code {
    name: "a model's wardrobe context",
    rva: 0x279_9490,
    bytes: "56 48 83 EC 20 31 D2 45",
};

/// Whether a colour key is one an item has in a context: `fn(context, item, variant) -> u8`
/// (SixM `VALID`).
pub const VALID: Code = Code {
    name: "an item's colour key",
    rva: 0x3E4_7940,
    bytes: "56 53 48 83 EC 28 44 89",
};

/// The function that builds the appearance's grouped records, three to a block, 40 bytes
/// apart: not called, its bytes vouch for the layout read below (SixM's fourth guard).
pub const RECORDS: Code = Code {
    name: "the appearance's grouped records",
    rva: 0x87_46B0,
    bytes: "41 57 41 56 56 57 53 48",
};

/// Every function called or relied on, in the order they are logged.
const CODES: [&Code; 7] = [
    &PED_OBJECT,
    &DESCRIBE,
    &PUT_ON,
    &APPEARANCE,
    &CONTEXT,
    &VALID,
    &RECORDS,
];

/// The normal colour key, put on when no other is wanted.
pub const BASE_VARIANT: u32 = 0x44E2_1C90;

/// The bytes of a ped's object that must be readable before it is used.
const OBJECT_BYTES: usize = 160;
/// Where an object keeps its handle, its model info, and the model info its data.
const HANDLE: u64 = 0x9C;
const MODEL_INFO: u64 = 0x20;
const MODEL_DATA: u64 = 0x60;
/// The highest wardrobe context there is (0 and 1); another reads as unknown.
const MOST_CONTEXT: u32 = 1;

/// The appearance's drawn records: their count, the first block pointer, records a block and
/// a record's size; in a record, its item and its category.
const DRAWN_COUNT: u64 = 0x160;
const DRAWN_BLOCKS: u64 = 0x168;
const RECORDS_PER_BLOCK: usize = 3;
const RECORD_BYTES: u64 = 40;
const RECORD_ITEM: u64 = 0x50;
const RECORD_CATEGORY: u64 = 0x54;
/// Where the next list's count lies, past the drawn records' block pointers.
const DRAWN_END: u64 = 0x2C0;
/// In the appearance: how many parts of its model's own it has.
const BASE_PARTS: u64 = 0x2C4;
/// The most pieces a person is drawn from that the record has room for: 43 blocks of three.
const MOST_DRAWN: usize = (DRAWN_END - DRAWN_BLOCKS) as usize / 8 * RECORDS_PER_BLOCK;

/// In an item's description: the third word's state byte (bits 16 to 23) set to "apply", what
/// the title's own mask code writes before putting it on; and the low byte a keyed description
/// has (its context above bit 4, 1 below).
const STATE_KEEP: u32 = 0xFF00_FFFF;
const STATE_APPLY: u32 = 0x000F_0000;
const KEYED_CONTEXT_SHIFT: u32 = 4;
const KEYED_MARK: u32 = 1;
/// The low byte of a word.
const LOW_BYTE: u32 = 0xFF;
/// Items put on in one call.
const ONE_ITEM: u64 = 1;

/// Whether this game has every function dressing needs, as its bytes say. Each is logged once;
/// the answer is kept.
pub fn supported(image: &Image) -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let held = all_hold(image, &CODES);
        if !held {
            tracing::warn!(
                "look: this game build does not have the functions that dress a person; \
                 every person keeps their model's own look"
            );
        }
        held
    })
}

/// What a piece put on became.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutOn {
    /// Asked: only a later reading of the ped proves it is on.
    Asked,
    /// Asked in its normal colour: the game has not the colour wanted for this model.
    Plain,
    /// The game has no such item for this model.
    Refused,
}

/// Run `work` with `ped`'s object and wardrobe context, under the script native lock: what it
/// reads cannot change before it acts. `None` when the ped, its model or its context cannot be
/// read, or this build is not supported.
///
/// # Safety
/// On the framework's script thread, inside its scope.
unsafe fn with_ped<R>(
    image: &Image,
    what: &'static str,
    ped: Guid,
    work: impl FnOnce(u64, u32) -> Option<R>,
) -> Option<R> {
    if !supported(image) {
        return None;
    }
    let mut work = Some(work);
    let mut out = None;
    let mut body = || {
        let value = ped;
        // SAFETY: the title's lookup of a ped by its value (bytes checked in `supported`).
        let object = unsafe {
            let lookup: unsafe extern "C" fn(*const Guid) -> u64 =
                std::mem::transmute(image.at(PED_OBJECT.rva) as usize);
            lookup(&raw const value)
        };
        if image.read::<OBJECT_BYTES>(object).is_none() {
            return;
        }
        let Some(model) = image
            .read_u64(object + MODEL_INFO)
            .filter(|&model| model != 0)
        else {
            return;
        };
        let Some(data) = image.read_u64(model + MODEL_DATA).filter(|&data| data != 0) else {
            return;
        };
        // SAFETY: the title's context of a model's data (bytes checked), on what it just read.
        let context = unsafe {
            let context_of: unsafe extern "C" fn(u64) -> u32 =
                std::mem::transmute(image.at(CONTEXT.rva) as usize);
            context_of(data)
        };
        if context > MOST_CONTEXT {
            return;
        }
        if let Some(work) = work.take() {
            out = work(object, context);
        }
    };
    // SAFETY: the caller's promise; the body calls only checked functions of the title.
    unsafe { crate::ui::under_native_lock(image, what, &mut body) };
    out
}

/// Put `item` on `ped` in colour `variant`, or in its normal colour (none, or a colour the item
/// has not in this model's context: then [`PutOn::Plain`]), as the title's own wardrobe does.
/// `None` when the ped cannot be read or this build is not supported.
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn put_on(image: &Image, ped: Guid, item: u32, variant: Option<u32>) -> Option<PutOn> {
    if item == 0 {
        return Some(PutOn::Refused);
    }
    // SAFETY: the caller's promise.
    unsafe {
        with_ped(image, "putting a piece on", ped, |object, context| {
            let valid: unsafe extern "C" fn(u32, u32, u32) -> u8 =
                std::mem::transmute(image.at(VALID.rva) as usize);
            let describe: unsafe extern "C" fn(*mut u32, u32, u32, u32) -> u64 =
                std::mem::transmute(image.at(DESCRIBE.rva) as usize);
            let put: unsafe extern "C" fn(*mut u32, u64, u64, *const u32, u64, *const u64) -> u64 =
                std::mem::transmute(image.at(PUT_ON.rva) as usize);
            // The colour wanted when the item has it in this model's context, else the normal
            // colour when it has that, else none.
            let wanted = variant.filter(|&key| valid(context, item, key) != 0);
            let plain = variant.is_some() && wanted.is_none();
            let colour = wanted.unwrap_or(BASE_VARIANT);
            let keyed = wanted.is_some() || valid(context, item, BASE_VARIANT) != 0;
            let (context, variant) = if keyed { (context, colour) } else { (0, 0) };
            let mut description = [0u32; 4];
            describe(description.as_mut_ptr(), item, context, variant);
            let mark = (context << KEYED_CONTEXT_SHIFT | KEYED_MARK) & LOW_BYTE;
            if description[0] != item
                || (keyed && (description[1] != variant || description[2] & LOW_BYTE != mark))
            {
                return Some(PutOn::Refused);
            }
            description[2] = description[2] & STATE_KEEP | STATE_APPLY;
            let mut answer = [0u32; 4];
            let list = [0u64; 4];
            put(
                answer.as_mut_ptr(),
                object,
                ONE_ITEM,
                description.as_ptr(),
                0,
                list.as_ptr(),
            );
            Some(if plain { PutOn::Plain } else { PutOn::Asked })
        })
    }
}

/// The appearance of `object`, under the lock `with_ped` holds.
fn appearance_of(image: &Image, object: u64) -> Option<u64> {
    let handle = image.read_u32(object + HANDLE)?;
    // SAFETY: the title's appearance lookup (bytes checked), under the lock `with_ped` holds.
    let appearance = unsafe {
        let lookup: unsafe extern "C" fn(u32) -> u64 =
            std::mem::transmute(image.at(APPEARANCE.rva) as usize);
        lookup(handle)
    };
    (appearance != 0).then_some(appearance)
}

/// The drawn records of `object`: (item, category) for each, or `None` when unreadable.
fn drawn_records(image: &Image, object: u64) -> Option<Vec<(u32, u32)>> {
    let appearance = appearance_of(image, object)?;
    let count = image.read_u32(appearance + DRAWN_COUNT)? as usize;
    if count > MOST_DRAWN {
        return None;
    }
    let mut drawn = Vec::with_capacity(count);
    for index in 0..count {
        let block_at = appearance + DRAWN_BLOCKS + 8 * (index / RECORDS_PER_BLOCK) as u64;
        let block = image.read_u64(block_at)?;
        if block == 0 {
            return None;
        }
        let record_at = block + RECORD_BYTES * (index % RECORDS_PER_BLOCK) as u64;
        let record = image.read_u64(record_at)?;
        if record == 0 {
            continue;
        }
        let item = image.read_u32(record + RECORD_ITEM)?;
        let category = image.read_u32(record + RECORD_CATEGORY)?;
        drawn.push((item, category));
    }
    Some(drawn)
}

/// Every piece `ped` is drawn with now, as (item, category), its model's own pieces too.
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn drawn(image: &Image, ped: Guid) -> Option<Vec<(u32, u32)>> {
    // SAFETY: the caller's promise.
    unsafe {
        with_ped(image, "reading a person's pieces", ped, |object, _| {
            drawn_records(image, object)
        })
    }
}

/// Takes the clothes and accessories off `ped` (with `may_go`, only the categories [`plan`]
/// lets go): what came off and what stayed, or why nothing did.
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn strip(image: &Image, ped: Guid, may_go: Option<&[u32]>) -> Result<Stripped, String> {
    if !supported(image) {
        return Err("clothes cannot be changed on this game build".into());
    }
    let starts = image.read::<{ strip::REMOVE_CHECKED }>(image.at(strip::REMOVE));
    if !starts.is_some_and(|got| strip::starts_right(&got)) {
        return Err("clothes cannot be taken off on this game build".into());
    }
    // SAFETY: the caller's promise.
    let done = unsafe {
        with_ped(image, "taking clothes off", ped, |object, _| {
            let worn = drawn_records(image, object)?;
            let (off, kept) = match plan(&worn, may_go) {
                Ok(planned) => planned,
                Err(why) => return Some(Err(why.to_owned())),
            };
            if !off.is_empty() {
                let slice = strip::Slice {
                    categories: off.as_ptr(),
                    count: off.len() as u32,
                    reserved: 0,
                };
                // SAFETY: the game's removal by category, first bytes checked above, under the
                // lock `with_ped` holds; `slice` and `off` outlive the call.
                let remove: unsafe extern "C" fn(u64, *const strip::Slice, u64, u64) =
                    std::mem::transmute(image.at(strip::REMOVE) as usize);
                remove(object, &raw const slice, 0, strip::FLAGS);
            }
            Some(Ok(Stripped {
                off: off.len(),
                kept,
            }))
        })
    };
    done.unwrap_or_else(|| Err("the person's clothes cannot be read now".into()))
}

/// Whether `ped` has the parts its model starts from, whatever it wears. Now and then the game makes a
/// person without them: it wears its pieces, but of its body only specks, the hair or nothing is ever
/// drawn, and it stays so. `None` when it cannot be read.
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn whole(image: &Image, ped: Guid) -> Option<bool> {
    // SAFETY: the caller's promise.
    unsafe {
        with_ped(image, "reading a person's own parts", ped, |object, _| {
            let appearance = appearance_of(image, object)?;
            Some(image.read_u32(appearance + BASE_PARTS)? != 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::code::{length, matches, runs};

    #[test]
    fn every_function_is_checked_by_its_first_eight_bytes() {
        for code in CODES {
            assert_eq!(length(code.bytes), 8, "{}", code.name);
            assert_eq!(runs(code.bytes).len(), 1, "{}: no wildcards", code.name);
        }
        assert_eq!(MOST_DRAWN, 129, "43 blocks of three");
    }

    #[test]
    fn another_image_is_refused() {
        // This build's bytes where PUT_ON is, and another build's.
        let this_build = [0x56u8, 0x57, 0x48, 0x81, 0xEC, 0x98, 0x00, 0x00];
        let read_from = |memory: [u8; 8]| {
            move |rva: u64, out: &mut [u8]| {
                let start = (rva - PUT_ON.rva) as usize;
                match memory.get(start..start + out.len()) {
                    Some(bytes) => {
                        out.copy_from_slice(bytes);
                        true
                    }
                    None => false,
                }
            }
        };
        assert!(matches(&PUT_ON, read_from(this_build)));
        let mut other = this_build;
        other[5] = 0x88;
        assert!(!matches(&PUT_ON, read_from(other)));
    }
}

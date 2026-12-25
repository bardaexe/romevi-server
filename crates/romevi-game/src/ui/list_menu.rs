// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Free words in the game's list menu (and the objective line) by **lending labels**: the game
//! builds a list menu row only from a text label, so a few labels the game rarely shows are
//! pointed at our words while a menu is open, and pointed back when it closes. The rows are then
//! made with the natives as the game's own scripts make them (the client does that:
//! `_CREATE_LOCALIZED_TEXT(0, label, nil)`, `_INSERT_LIST_MENU_ITEM`, `_OPEN_LIST_MENU_AT_COORDS`).
//!
//! A label's entry in the text table is `{vtable, words}`; only plain entries (whose words getter
//! is the plain one) are lent. The table is read and written under its own lock, the one
//! `DOES_TEXT_LABEL_EXIST` takes (named by its `lea rdi, [lock]`). Words given are never freed:
//! the game may still hold one a moment after its label is given back.
//!
//! Ported from SixM (`mods/sixm/src/list_menu.rs`, GPL-3.0-or-later); the recipe, the
//! addresses and the labels lent come from vise-skate (github.com/xdyujx/vise-skate, Copyright (c)
//! 2026 xdyujx, MIT) and VISE (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT). Every
//! function is compared with its bytes before the first call.

use std::collections::HashMap;
use std::ffi::CString;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use super::code;
use super::{FIND_ENTRY, GET_WORDS, LABEL_EXISTS, LOCK, UNLOCK};
use crate::image::Image;

/// Any of the text tables, for the entry lookup.
const ANY_TABLE: u64 = 0xFFFF_FFFF_0000_0000;

/// The labels lent: ones the game rarely shows. The list menu uses the first [`MENU_LABELS`];
/// the last is the objective line's.
pub const POOL: [&str; 12] = [
    "INTERACT_DEFUSE",
    "INTERACT_THREATEN",
    "INTERACT_INTIMIDATE",
    "INTERACT_LOOT",
    "INTERACT_ROB",
    "INTERACT_INSPECT",
    "INTERACT_SEARCH",
    "INTERACT_SELL",
    "INTERACT_GIVE",
    "INTERACT_HELP",
    "INTERACT_BUY",
    "INTERACT_DRINK",
];
/// How many labels a list menu page may lend.
pub const MENU_LABELS: usize = POOL.len() - 1;
/// The label the objective line lends.
pub const OBJECTIVE_LABEL: usize = POOL.len() - 1;
/// Bytes of words a label takes.
pub const MOST_WORDS: usize = 120;

/// The game's hash of a label (lower-cased one-at-a-time).
pub const fn joaat(text: &str) -> u32 {
    let bytes = text.as_bytes();
    let mut hash: u32 = 0;
    let mut i = 0;
    while i < bytes.len() {
        hash = hash.wrapping_add(bytes[i].to_ascii_lowercase() as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
        i += 1;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

/// The hash of pool slot `slot`.
pub fn label(slot: usize) -> Option<u32> {
    POOL.get(slot).map(|name| joaat(name))
}

#[derive(Default)]
struct State {
    /// Labels lent now.
    lent: Vec<u32>,
    /// The game's own words of every label ever lent.
    originals: HashMap<u32, usize>,
    /// Every distinct set of words given, never freed.
    kept: HashMap<String, usize>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Whether this game's text table functions are where they are expected (checked once).
pub fn supported(image: &Image) -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        code::all_hold(
            image,
            &[&LABEL_EXISTS, &FIND_ENTRY, &GET_WORDS, &LOCK, &UNLOCK],
        ) && text_lock(image).is_some()
    })
}

/// The text lock, read from `DOES_TEXT_LABEL_EXIST`'s `lea rdi, [lock]` (at +7, its
/// displacement at +10).
fn text_lock(image: &Image) -> Option<u64> {
    let lea = image.at(LABEL_EXISTS.rva + 7);
    let mut displacement = [0u8; 4];
    image.read_into(lea + 3, &mut displacement).then(|| {
        lea.wrapping_add(7)
            .wrapping_add_signed(i64::from(i32::from_le_bytes(displacement)))
    })
}

/// Run `f` on each label's words slot (`None` for a label that is not a plain loaded entry),
/// all under one hold of the text lock. False when the call faulted.
///
/// # Safety
/// On the framework's script thread, inside its scope; [`supported`] said yes.
unsafe fn with_entries(
    image: &Image,
    labels: &[u32],
    f: &mut dyn FnMut(usize, Option<&AtomicUsize>),
) -> bool {
    let Some(lock) = text_lock(image) else {
        return false;
    };
    let find = image.at(FIND_ENTRY.rva) as usize;
    let plain = image.at(GET_WORDS.rva) as usize;
    let mut body = || {
        // SAFETY: the lookup was checked against its bytes; an entry it gives is the game's,
        // read and written under the table's own lock (held around this body).
        unsafe {
            let find: unsafe extern "C" fn(*mut u64, u32, bool, usize) -> usize =
                std::mem::transmute(find);
            for (index, &label) in labels.iter().enumerate() {
                let mut selector = ANY_TABLE;
                let entry = find(&mut selector, label, true, 0);
                let words = (entry != 0 && entry.is_multiple_of(8))
                    .then(|| *(entry as *const usize))
                    .filter(|&vtable| vtable != 0 && *((vtable + 8) as *const usize) == plain)
                    .map(|_| &*((entry + 8) as *const AtomicUsize));
                f(index, words);
            }
        }
    };
    // SAFETY: the caller's promise.
    unsafe { super::guarded(image, "lending labels", lock, &mut body) }
}

/// Give every lent label its own words back (only where it still holds ours).
///
/// # Safety
/// As [`with_entries`].
unsafe fn give_back_all(image: &Image, state: &mut State, only: Option<&[u32]>) {
    let ours: Vec<usize> = state.kept.values().copied().collect();
    let (back, keep): (Vec<u32>, Vec<u32>) = std::mem::take(&mut state.lent)
        .into_iter()
        .partition(|label| only.is_none_or(|only| only.contains(label)));
    state.lent = keep;
    let originals: Vec<Option<usize>> = back
        .iter()
        .map(|l| state.originals.get(l).copied())
        .collect();
    // SAFETY: the caller's promise.
    unsafe {
        with_entries(image, &back, &mut |index, words| {
            if let (Some(words), Some(original)) = (words, originals[index])
                && ours.contains(&words.load(Ordering::SeqCst))
            {
                words.store(original, Ordering::SeqCst);
            }
        });
    }
}

/// Point pool slots `first..first + words.len()` at `words`; their labels (hashes), in order.
/// Labels lent before in those slots are given back first. An error (and nothing lent) when the
/// table is not supported, a slot is outside the pool, or a label is not loaded.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn lend(image: &Image, first: usize, words: &[String]) -> Result<Vec<u32>, String> {
    if !supported(image) {
        return Err("this game's text table is not where it is expected".into());
    }
    let labels: Vec<u32> = (first..first + words.len())
        .map(label)
        .collect::<Option<_>>()
        .ok_or_else(|| format!("at most {} labels from slot {first}", POOL.len()))?;
    code::first_use(&FIND_ENTRY);
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(State::default);
    // SAFETY: the caller's promise.
    unsafe { give_back_all(image, state, Some(&labels)) };
    let pointers: Vec<usize> = words
        .iter()
        .map(|text| {
            let text = super::plain_words(text, MOST_WORDS);
            let key = text.to_string_lossy().into_owned();
            *state
                .kept
                .entry(key)
                .or_insert_with(|| Box::leak(CString::into_boxed_c_str(text)).as_ptr() as usize)
        })
        .collect();
    let kept: Vec<usize> = state.kept.values().copied().collect();
    let mut swapped: Vec<Option<usize>> = vec![None; labels.len()];
    // SAFETY: the caller's promise.
    let ran = unsafe {
        with_entries(image, &labels, &mut |index, slot| {
            swapped[index] = slot.map(|slot| slot.swap(pointers[index], Ordering::SeqCst));
        })
    };
    for (index, original) in swapped.iter().enumerate() {
        if let Some(original) = *original {
            if !kept.contains(&original) {
                state.originals.insert(labels[index], original);
            }
            state.lent.push(labels[index]);
        }
    }
    if let Some(missing) = swapped.iter().position(Option::is_none).filter(|_| ran) {
        // SAFETY: the caller's promise.
        unsafe { give_back_all(image, state, Some(&labels)) };
        return Err(format!("the label {} is not loaded", POOL[first + missing]));
    }
    if !ran {
        return Err("the text table faulted".into());
    }
    Ok(labels)
}

/// Give the labels of slots `first..first + count` their own words back.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn give_back(image: &Image, first: usize, count: usize) {
    if !supported(image) {
        return;
    }
    let labels: Vec<u32> = (first..first + count).filter_map(label).collect();
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(state) = guard.as_mut() {
        // SAFETY: the caller's promise.
        unsafe { give_back_all(image, state, Some(&labels)) };
    }
}

/// Give every lent label back (the session ended).
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn give_all_back(image: &Image) {
    if !supported(image) {
        return;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(state) = guard.as_mut() {
        // SAFETY: the caller's promise.
        unsafe { give_back_all(image, state, None) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_hash_as_the_game_does() {
        // The one-at-a-time hash, lower-cased: as the natives table's hashes.
        assert_eq!(joaat("a"), 0xCA2E_9442);
        assert_eq!(joaat("INTERACT_BUY"), joaat("interact_buy"));
        assert_eq!(label(0), Some(joaat("INTERACT_DEFUSE")));
        assert_eq!(label(POOL.len()), None);
        assert_eq!(label(OBJECTIVE_LABEL), Some(joaat("INTERACT_DRINK")));
        assert_eq!(MENU_LABELS, 11);
    }

    #[test]
    fn the_pool_has_no_label_twice() {
        for (i, a) in POOL.iter().enumerate() {
            assert!(!POOL[i + 1..].contains(a), "{a}");
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own texts (labels) with other words: what a tile of ours is named by, and the words
//! of a screen it borrows.
//!
//! The title keeps each loaded text as an entry `{vtable, words}`; a plain text's vtable has the
//! words getter ([`crate::ui::GET_WORDS`]) at slot 1. With the text tables' lock held, the entry
//! of a label is found by the title's lookup ([`crate::ui::FIND_ENTRY`]) and its words pointer
//! is set to ours in one aligned store ([`set`]); the game's are put back when done ([`clear`]).
//! A table loaded again (a language change) brings the game's words back, so they are put back
//! once a second ([`tick`]).
//!
//! **Labels of our own** ([`label`]). The lookup is detoured at its entry: a hash in our range
//! ([`OURS_FIRST`] on) is answered with an entry of ours before the title looks. The vtable's code
//! and the entries live in memory that is never freed. A hash the title has a text under is never
//! used.
//!
//! Ported from FasterMP's `mods/sixm/src/game_text.rs` (pull request #325, by RoxiiCz).

use std::collections::HashMap;
use std::ffi::CString;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::code;
use crate::callhook;
use crate::image::Image;

/// Any of the text tables, for the lookup.
const ANY_TABLE: u64 = 0xFFFF_FFFF_0000_0000;
/// Longest words, in bytes.
pub const MOST_BYTES: usize = 255;
/// Labels with other words at once.
const MOST_LABELS: usize = 128;
/// Bytes of words ever kept (they are never freed: an entry may still point at them).
const MOST_KEPT: usize = 256 * 1024;
const KEEP_EVERY: Duration = Duration::from_secs(1);
/// Where an entry's words pointer sits, and the vtable slot of the words getter.
const ENTRY_WORDS: usize = 8;
const GETTER_SLOT: usize = 8;
/// An entry's bytes read to check it.
const ENTRY_BYTES: usize = 16;
/// The `lea rdi, [lock]` in `DOES_TEXT_LABEL_EXIST`: where it is, where its displacement is, and
/// its length.
const LEA_AT: u64 = 7;
const LEA_DISPLACEMENT: u64 = 3;
const LEA_LENGTH: u64 = 7;

struct Slot {
    ours: usize,
    original: usize,
}

#[derive(Default)]
struct State {
    slots: HashMap<u32, Slot>,
    /// Words kept, by their text: one copy each, for the process.
    kept: HashMap<String, usize>,
    kept_bytes: usize,
    kept_at: Option<Instant>,
    /// Labels of our own, by their words.
    labels: HashMap<String, u32>,
    next_label: usize,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The text lock, found at install.
static TEXT_LOCK: AtomicUsize = AtomicUsize::new(0);

fn with<R>(work: impl FnOnce(&mut State) -> R) -> R {
    let mut state = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    work(state.get_or_insert_with(State::default))
}

/// The title's base once install found the text lock.
fn ready() -> Result<usize, String> {
    let base = super::base().ok_or("no game")?;
    (TEXT_LOCK.load(Ordering::Acquire) != 0)
        .then_some(base)
        .ok_or_else(|| "the text table is not followed".to_owned())
}

/// The entry of `label`, if it is a plain text or one of ours; with the lock held.
///
/// # Safety
/// The text lock is held; `base` is the checked title.
unsafe fn entry(base: usize, label: u32) -> Option<usize> {
    // SAFETY: the title's lookup (checked), with its lock held.
    let find: extern "system" fn(*mut u64, u32, bool, usize) -> usize =
        unsafe { std::mem::transmute(base + code::FIND.code.rva as usize) };
    let mut selector = ANY_TABLE;
    let found = find(&mut selector, label, true, 0);
    let mut bytes = [0u8; ENTRY_BYTES];
    if found == 0 || !super::copy(found, &mut bytes) {
        return None;
    }
    let vtable = super::word(found)?;
    let plain = base + crate::ui::GET_WORDS.rva as usize;
    (vtable != 0
        && (vtable == VTABLE.load(Ordering::Acquire)
            || super::word(vtable + GETTER_SLOT) == Some(plain)))
    .then_some(found)
}

/// `work` with the title's text lock held.
fn locked<R>(base: usize, work: impl FnOnce() -> R) -> R {
    // SAFETY: the title's lock functions (checked by `code::APPS`), on its text lock.
    let (lock, unlock): (extern "system" fn(usize), extern "system" fn(usize)) = unsafe {
        (
            std::mem::transmute::<usize, extern "system" fn(usize)>(
                base + crate::lock::ACQUIRE as usize,
            ),
            std::mem::transmute::<usize, extern "system" fn(usize)>(
                base + crate::lock::RELEASE as usize,
            ),
        )
    };
    let text_lock = TEXT_LOCK.load(Ordering::Acquire);
    lock(text_lock);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    unlock(text_lock);
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

fn words_of(entry: usize) -> usize {
    // SAFETY: an entry found with the lock held, 16 bytes readable.
    unsafe { ((entry + ENTRY_WORDS) as *const usize).read_volatile() }
}

fn put(entry: usize, words: usize) {
    // SAFETY: as above; one aligned store, so a reader sees the old words or the new.
    unsafe { ((entry + ENTRY_WORDS) as *mut usize).write_volatile(words) };
}

/// Words fit for a text: 1 to [`MOST_BYTES`] bytes, no control characters.
pub fn fit(words: &str) -> Result<(), String> {
    if words.is_empty() || words.len() > MOST_BYTES || words.chars().any(char::is_control) {
        return Err(format!(
            "words: 1 to {MOST_BYTES} bytes, no control characters"
        ));
    }
    Ok(())
}

fn keep(state: &mut State, words: &str) -> Result<usize, String> {
    if let Some(&at) = state.kept.get(words) {
        return Ok(at);
    }
    if state.kept_bytes + words.len() + 1 > MOST_KEPT {
        return Err("no room for more words".into());
    }
    let words_c = CString::new(words).map_err(|_| "words: no NUL".to_owned())?;
    // Never freed: an entry of the title's may point at it later.
    let at = words_c.into_raw() as usize;
    state.kept_bytes += words.len() + 1;
    state.kept.insert(words.to_owned(), at);
    Ok(at)
}

/// `label` shows `words`: whether the label is a loaded text.
pub fn set(label: u32, words: &str) -> Result<bool, String> {
    fit(words)?;
    let base = ready()?;
    with(|state| {
        if !state.slots.contains_key(&label) && state.slots.len() >= MOST_LABELS {
            return Err(format!("at most {MOST_LABELS} labels"));
        }
        let ours = keep(state, words)?;
        let before = state
            .slots
            .get(&label)
            .map(|slot| (slot.ours, slot.original));
        let found = locked(base, || {
            // SAFETY: the lock is held, the title checked.
            let entry = unsafe { entry(base, label) }?;
            let now = words_of(entry);
            // Words of ours still there: the game's own are the ones kept.
            let original = match before {
                Some((had, original)) if now == had => original,
                _ => now,
            };
            put(entry, ours);
            Some(original)
        });
        match found {
            Some(original) => {
                state.slots.insert(label, Slot { ours, original });
                Ok(true)
            }
            None => {
                state.slots.remove(&label);
                Ok(false)
            }
        }
    })
}

/// The game's words back for `label`, if they were changed.
pub fn clear(label: u32) -> bool {
    let Ok(base) = ready() else {
        return false;
    };
    with(|state| {
        let Some(slot) = state.slots.remove(&label) else {
            return false;
        };
        locked(base, || {
            // SAFETY: the lock is held, the title checked.
            if let Some(entry) = unsafe { entry(base, label) }
                && words_of(entry) == slot.ours
            {
                put(entry, slot.original);
            }
        });
        true
    })
}

/// Once a second: words a reloaded table took away are put back.
pub fn tick(_image: &Image) {
    let Ok(base) = ready() else { return };
    with(|state| {
        if state.slots.is_empty() || state.kept_at.is_some_and(|at| at.elapsed() < KEEP_EVERY) {
            return;
        }
        state.kept_at = Some(Instant::now());
        let mut gone = Vec::new();
        locked(base, || {
            for (label, slot) in state.slots.iter_mut() {
                // SAFETY: the lock is held, the title checked.
                match unsafe { entry(base, *label) } {
                    None => gone.push(*label),
                    Some(entry) => {
                        let now = words_of(entry);
                        if now != slot.ours {
                            slot.original = now;
                            put(entry, slot.ours);
                        }
                    }
                }
            }
        });
        for label in gone {
            state.slots.remove(&label);
        }
    });
}

// ---- labels of our own -----------------------------------------------------------------------

/// Our hashes ("SXM" + 1 on, as FasterMP numbers them), and how many.
const OURS_FIRST: u32 = 0x5358_4D01;
const OURS_MOST: usize = 256;
/// What the lookup tells its caller about the table an entry of ours is in.
const OURS_TABLE: u64 = 0xFFFF_FFFE_A5B6_7FD4;
static OUR_HASH: [AtomicU32; OURS_MOST] = [const { AtomicU32::new(0) }; OURS_MOST];
static OUR_ENTRY: [AtomicUsize; OURS_MOST] = [const { AtomicUsize::new(0) }; OURS_MOST];
static FIND_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static VTABLE: AtomicUsize = AtomicUsize::new(0);
/// The vtable's slots, and the one with the words getter.
const VTABLE_SLOTS: usize = 6;
const WORDS_SLOT: usize = 1;

/// `get(self, _, record)`: the words to record+0x18, true; false without.
pub(super) const GET_CODE: [u8; 19] = [
    0x48, 0x8B, 0x41, 0x08, // mov rax, [rcx+8]
    0x48, 0x85, 0xC0, // test rax, rax
    0x74, 0x07, // jz none
    0x49, 0x89, 0x40, 0x18, // mov [r8+18h], rax
    0xB0, 0x01, // mov al, 1
    0xC3, // ret
    0x31, 0xC0, // none: xor eax, eax
    0xC3,
];
/// Every other slot: `false`.
const OTHER_CODE: [u8; 3] = [0x31, 0xC0, 0xC3];

extern "system" fn on_find(table: usize, hash: u32, exact: u8, found: usize) -> usize {
    let i = hash.wrapping_sub(OURS_FIRST) as usize;
    if i < OURS_MOST && OUR_HASH[i].load(Ordering::Acquire) == hash {
        let entry = OUR_ENTRY[i].load(Ordering::Acquire);
        if entry != 0 {
            for at in [table, found] {
                if at != 0 {
                    // SAFETY: the caller's out slot for the table.
                    unsafe { (at as *mut u64).write_unaligned(OURS_TABLE) };
                }
            }
            return entry;
        }
    }
    // SAFETY: set before the entry was changed.
    let go: extern "system" fn(usize, u32, u8, usize) -> usize =
        unsafe { std::mem::transmute(FIND_TRAMPOLINE.load(Ordering::Acquire)) };
    go(table, hash, exact, found)
}

/// The text lock, read from `DOES_TEXT_LABEL_EXIST`'s `lea rdi, [lock]`.
fn text_lock(image: &Image) -> Option<u64> {
    let lea = image.at(crate::ui::LABEL_EXISTS.rva + LEA_AT);
    let mut displacement = [0u8; 4];
    image
        .read_into(lea + LEA_DISPLACEMENT, &mut displacement)
        .then(|| {
            lea.wrapping_add(LEA_LENGTH)
                .wrapping_add_signed(i64::from(i32::from_le_bytes(displacement)))
        })
}

/// The text lock found, our vtable made and the lookup detoured. At attach only.
pub(super) fn install(image: &Image) -> Result<(), String> {
    let lock = text_lock(image).ok_or("no text lock")?;
    let near = image.at(code::FIND.code.rva) as usize;
    let get = callhook::place(near, &GET_CODE).map_err(|error| error.to_string())?;
    let other = callhook::place(near, &OTHER_CODE).map_err(|error| error.to_string())?;
    let mut table = [other; VTABLE_SLOTS];
    table[WORDS_SLOT] = get;
    // Never freed: an entry the title holds may name it later.
    let table = Box::leak(Box::new(table)) as *mut [usize; VTABLE_SLOTS] as usize;
    super::home::detour(
        image,
        &code::FIND,
        on_find as *const () as usize,
        &FIND_TRAMPOLINE,
    )?;
    VTABLE.store(table, Ordering::Release);
    TEXT_LOCK.store(lock as usize, Ordering::Release);
    Ok(())
}

/// A label of our own showing `words`: the same words, the same label. It keeps its words for
/// the session (another set of words is [`set`] on it).
pub fn label(words: &str) -> Result<u32, String> {
    fit(words)?;
    let base = ready()?;
    let vtable = VTABLE.load(Ordering::Acquire);
    with(|state| {
        if let Some(&hash) = state.labels.get(words) {
            return Ok(hash);
        }
        while state.next_label < OURS_MOST {
            let i = state.next_label;
            state.next_label += 1;
            let hash = OURS_FIRST + i as u32;
            // Not served yet, so this asks the title alone.
            let taken = locked(base, || {
                // SAFETY: the title's lookup (checked), with its lock held.
                let find: extern "system" fn(*mut u64, u32, bool, usize) -> usize =
                    unsafe { std::mem::transmute(base + code::FIND.code.rva as usize) };
                let mut selector = ANY_TABLE;
                find(&mut selector, hash, true, 0) != 0
            });
            if taken {
                continue;
            }
            let words_at = keep(state, words)?;
            let entry = Box::leak(Box::new([vtable, words_at])) as *mut [usize; 2] as usize;
            OUR_ENTRY[i].store(entry, Ordering::Release);
            OUR_HASH[i].store(hash, Ordering::Release);
            state.labels.insert(words.to_owned(), hash);
            return Ok(hash);
        }
        Err(format!("at most {OURS_MOST} labels of our own"))
    })
}

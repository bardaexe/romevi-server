// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own UI, for server resources: world interactions, button prompts, the list menu
//! and HUD notices (`docs/design/GAME-UI.md`). What is here touches the title directly: the
//! functions the natives cannot reach (free words in a prompt, an interaction and a menu row, a
//! notice's record), each checked against its bytes ([`code`]) before its first call. The map's
//! own parts near a place ([`map_parts`], ported from FasterMP) are here too, for a resource's
//! own prompt and page at one: the same checks, the same lock.
//!
//! Every function here runs on the framework's script thread, inside its scope (the features'
//! tick), and under the lock the game's own callers take: the script native lock for what a
//! native would do, the text lock for the text table. A fault inside ends the game as a native's
//! does (`crate::natives::fault_checked`), since the lock may be held.
//!
//! The recipes, addresses and record layouts come from SixM (`mods/sixm/src/game_notice.rs`,
//! `game_prompt.rs`, `game_interaction.rs`, `list_menu.rs`; GPL-3.0-or-later), which has them
//! from VISE (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT) and vise-skate
//! (github.com/xdyujx/vise-skate, Copyright (c) 2026 xdyujx, MIT). Both MIT notices are in
//! the root `NOTICE.md`.

pub mod code;
pub mod interaction;
pub mod list_menu;
pub mod map_parts;
pub mod notice;
mod notice_fit;
pub mod open_screens;
pub mod pause;
pub mod portraits;
pub mod prompt;
pub mod screen_text;
pub mod settings_rows;
pub mod switch_tiles;

use std::sync::Mutex;

use code::Code;

use crate::image::Image;

/// The direct function of the title running now, for the message that ends the game if it
/// faults ([`running`]).
static RUNNING: Mutex<Option<&'static str>> = Mutex::new(None);

/// The name of the UI function of the title the framework is inside now, if any: what a fault
/// handler names when the faulting call was not a native.
pub fn running() -> Option<&'static str> {
    RUNNING.lock().ok().and_then(|running| *running)
}

struct Body<'a> {
    body: &'a mut dyn FnMut(),
}

unsafe extern "C" fn run_body(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `Body` on `guarded`'s stack, alive through the call.
    unsafe { ((*argument.cast::<Body>()).body)() }
}

/// Run `body` under `lock` (taken and let go with the title's own functions), inside the guard:
/// a fault ends the game as a native's does (`crate::natives::fault_checked`), since the lock may
/// be held. `what` names it for that message. False when it faulted (and no fault handler ended
/// the game: only in tests).
///
/// # Safety
/// On the framework's script thread, inside its scope; `lock` is a lock of the title that its
/// own code takes with [`crate::lock::ACQUIRE`]; `body` calls only functions of the title whose
/// bytes were checked, with what they take.
pub(crate) unsafe fn guarded(
    image: &Image,
    what: &'static str,
    lock: u64,
    body: &mut dyn FnMut(),
) -> bool {
    let acquire = image.at(crate::lock::ACQUIRE);
    let release = image.at(crate::lock::RELEASE);
    let mut locked = || {
        // SAFETY: the title's own lock functions (checked: `LOCK`, `UNLOCK`), on its lock.
        unsafe {
            let take: unsafe extern "C" fn(u64) = std::mem::transmute(acquire as usize);
            let give: unsafe extern "C" fn(u64) = std::mem::transmute(release as usize);
            take(lock);
            body();
            give(lock);
        }
    };
    let mut call = Body { body: &mut locked };
    let outer = RUNNING
        .lock()
        .ok()
        .and_then(|mut running| running.replace(what));
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; `call` lives on this frame through the guarded call.
    let outcome = unsafe { crate::guard::call(run_body, (&raw mut call).cast()) };
    let faulted = match outcome {
        Ok(()) => false,
        Err(fault) => {
            crate::natives::fault_checked(image, None, before, fault);
            true
        }
    };
    if let Ok(mut running) = RUNNING.lock() {
        *running = outer;
    }
    !faulted
}

/// [`guarded`] under the script native lock, as the natives run.
///
/// # Safety
/// As [`guarded`].
pub(crate) unsafe fn under_native_lock(
    image: &Image,
    what: &'static str,
    body: &mut dyn FnMut(),
) -> bool {
    // SAFETY: the caller's promise; the native lock is the title's.
    unsafe { guarded(image, what, image.at(crate::lock::SCRIPT_LOCK), body) }
}

/// Text the title can take: no NUL or control characters, at most `most` bytes, cut at a
/// character.
pub fn words(text: &str, most: usize) -> std::ffi::CString {
    let mut clean: String = text.chars().filter(|c| !c.is_control()).collect();
    if clean.len() > most {
        let mut end = most;
        while !clean.is_char_boundary(end) {
            end -= 1;
        }
        clean.truncate(end);
    }
    // No NUL is left: the conversion cannot fail.
    std::ffi::CString::new(clean).unwrap_or_default()
}

/// [`words`] for a text that is not known to be read as HTML, as a notice's is: `<` and `>` become
/// the signs that look like them, so no text brings marks of its own.
pub fn plain_words(text: &str, most: usize) -> std::ffi::CString {
    words(
        &text.replace('<', "\u{2039}").replace('>', "\u{203A}"),
        most,
    )
}

// --- Notices (`notice`) ------------------------------------------------------------------------

/// The message manager: `fn() -> manager`.
pub const NOTICE_MANAGER: Code = Code {
    name: "the message manager",
    rva: 0x139_0610,
    bytes: "48 8B 05 ?? ?? ?? ?? C3",
};
/// Post a record to the manager's queue: `fn(manager, type, record) -> id`.
pub const NOTICE_POST: Code = Code {
    name: "posting a message",
    rva: 0x1CA_1CD0,
    bytes: "56 57 55 53 48 83 EC 38 4C 89 C6 45 8B 40 34",
};
/// The title's allocator: `fn(size) -> block`.
pub const ALLOCATE: Code = Code {
    name: "the allocator",
    rva: 0x4F9_7130,
    bytes: "BA 10 00 00 00 E9",
};
/// A message string field's setter: `fn(field, const char*)`.
pub const NOTICE_SET_STRING: Code = Code {
    name: "a message's string setter",
    rva: 0xC1_B970,
    bytes: "56 57 48 83 EC 28 48 89 CE 48 89 D1 BA FF FF FF FF",
};
/// The constructors of the five kinds: `fn(record) -> record`.
pub const NOTICE_BANNER: Code = Code {
    name: "the banner message's constructor",
    rva: 0x587_B1A0,
    bytes: "56 48 83 EC 20 31 D2 48 89 CE E8",
};
pub const NOTICE_BIG: Code = Code {
    name: "the big message's constructor",
    rva: 0x237_E6E0,
    bytes: "56 48 83 EC 20 BA 01 00 00 00 48 89 CE E8",
};
pub const NOTICE_TIP: Code = Code {
    name: "the tip message's constructor",
    rva: 0x237_EA50,
    bytes: "56 48 83 EC 20 BA 04 00 00 00 48 89 CE E8",
};
pub const NOTICE_TOAST: Code = Code {
    name: "the toast message's constructor",
    rva: 0x5A7_A130,
    bytes: "56 48 83 EC 20 BA 0B 00 00 00 48 89 CE E8",
};
pub const NOTICE_CARD: Code = Code {
    name: "the card message's constructor",
    rva: 0x237_F0E0,
    bytes: "56 48 83 EC 20 BA 0C 00 00 00 48 89 CE E8",
};

/// The player's text size, from the settings: `fn() -> 1..=4`, as `notice_fit::Rooms::at` takes it.
pub const TEXT_SIZE: Code = Code {
    name: "the text size setting",
    rva: 0x5CA_0B10,
    bytes: "48 83 EC 28 48 8B 05 ?? ?? ?? ?? 48 8B 48 08 48 8B 01 FF 50 48 8B 80 E4 02 00 00 48 83 C4 28 C3",
};

// --- Button prompts (`prompt`) -----------------------------------------------------------------

/// A prompt by its handle: `fn(handle) -> prompt`.
pub const PROMPT_LOOKUP: Code = Code {
    name: "the prompt lookup",
    rva: 0x29E_8D30,
    bytes: "56 48 83 EC 20 E8",
};
/// A prompt's plain-text setter: `fn(prompt, 0, const char*)`.
pub const PROMPT_SET_TEXT: Code = Code {
    name: "the prompt's text setter",
    rva: 0x50_8D30,
    bytes: "48 85 C9 74 12 4D 85 C0 75 05 E9",
};

// --- World interactions (`interaction`) --------------------------------------------------------

/// What `_SET_PLAYER_ACTION_PROMPT_LABEL_TEXT` hands its string to: `fn(id, const char*)`;
/// nothing for an id that is not a live interaction.
pub const INTERACTION_SET_TEXT: Code = Code {
    name: "the interaction's text setter",
    rva: 0x20F_48D0,
    bytes: "41 56 56 57 53 48 83 EC 38 48 89 D3 E8",
};

// --- The text table (`list_menu`) --------------------------------------------------------------

/// `DOES_TEXT_LABEL_EXIST`'s body: its first `lea rdi, [lock]` names the text lock.
pub const LABEL_EXISTS: Code = Code {
    name: "the text label lookup",
    rva: 0x1CD_5270,
    bytes: "56 57 53 48 83 EC 30 48 8D 3D ?? ?? ?? ?? 89 CE 48 89 F9 E8",
};
/// `entry* find(selector*, label, by_hash, 0)`: a label's entry, `{vtable, words}`.
pub const FIND_ENTRY: Code = Code {
    name: "the text entry lookup",
    rva: 0x375_80D0,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 78 C5 F9 7F 74 24 60",
};
/// A plain text entry's words getter (its vtable's second slot).
pub const GET_WORDS: Code = Code {
    name: "a plain text entry's words getter",
    rva: 0x375_6770,
    bytes: "48 8B 41 08 C5 F8 57 C0 49 89 40 18 C4 C1 78 11 00 66 41 C7 40 10 00 00 48 83 79 08 00 0F 95 C0 C3",
};
/// Taking a lock of the title (the script native lock's and the text lock's): `fn(lock)`.
pub const LOCK: Code = Code {
    name: "taking a lock",
    rva: crate::lock::ACQUIRE,
    bytes: "41 57 41 56 56 57 55 53 48 83 EC 28 8B 69 1C 48",
};
/// Letting it go: `fn(lock)`.
pub const UNLOCK: Code = Code {
    name: "letting a lock go",
    rva: crate::lock::RELEASE,
    bytes: "48 8B 01 FF 49 10 75 ?? 49 B8 00 00 00 00 FF FF",
};

/// Every function of the title this module calls, for the check of the image file.
pub const ALL: [&Code; 18] = [
    &NOTICE_MANAGER,
    &NOTICE_POST,
    &ALLOCATE,
    &NOTICE_SET_STRING,
    &NOTICE_BANNER,
    &NOTICE_BIG,
    &NOTICE_TIP,
    &NOTICE_TOAST,
    &NOTICE_CARD,
    &TEXT_SIZE,
    &PROMPT_LOOKUP,
    &PROMPT_SET_TEXT,
    &INTERACTION_SET_TEXT,
    &LABEL_EXISTS,
    &FIND_ENTRY,
    &GET_WORDS,
    &LOCK,
    &UNLOCK,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_function_has_a_working_pattern_inside_the_image() {
        for code in ALL {
            assert!(!code::runs(code.bytes).is_empty(), "{}", code.name);
            assert!(
                code.rva + code::length(code.bytes) as u64 <= crate::image::MIN_IMAGE_SIZE,
                "{}",
                code.name
            );
        }
        for (i, a) in ALL.iter().enumerate() {
            for b in &ALL[i + 1..] {
                assert_ne!(a.rva, b.rva, "{} and {}", a.name, b.name);
            }
        }
    }

    /// Every function, checked against the image file of the supported build itself. The file is
    /// not in the repository: set `ROMEVI_GAME_IMAGE` to its path to run this check (it is
    /// skipped without it, as in CI).
    #[test]
    fn every_function_starts_with_its_bytes_in_the_image_file() {
        let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
            eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
            return;
        };
        let file = std::fs::read(&path).expect("the image file named by ROMEVI_GAME_IMAGE");
        for code in ALL {
            let held = code::matches(code, |rva, out| {
                match code::file_bytes(&file, rva, out.len()) {
                    Some(bytes) => {
                        out.copy_from_slice(bytes);
                        true
                    }
                    None => false,
                }
            });
            assert!(held, "{} (+{:#X}) does not match", code.name, code.rva);
        }
    }
}

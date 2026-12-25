// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A blip's name on the map with a resource's own words. The natives name a blip only from a
//! text label the game has (`_BLIP_SET_TEXT_BY_HASH`) or from a script text object a resource
//! cannot make (`_BLIP_SET_TEXT`); both end in one function of the title that takes a text
//! `{words, hash}`. The framework builds that text from plain words and hands it over itself,
//! as `_BLIP_SET_TEXT`'s worker (`+0x44F85E0`) does once it has the words, under the script
//! native lock: the blip by its handle, a text made from the words, the blip given it (it keeps
//! a copy), the text freed (`docs/design/NATIVES-TRACED.md`, "Blips, fades and passing
//! through"). Each function is compared with its bytes before the first call.

use std::ffi::c_char;
use std::sync::OnceLock;

use crate::image::Image;
use crate::ui::code::{self, Code};

/// A blip by its script handle: `fn(handle: i32) -> blip`, null when there is none. Read in
/// `_BLIP_SET_TEXT_BY_HASH`'s worker (`+0x20F47F0`).
pub const BLIP_LOOKUP: Code = Code {
    name: "the blip lookup",
    rva: 0x154_46D0,
    bytes: "56 48 83 EC 20 89 CE E8",
};
/// A text from words: `fn(out: *mut Text, words: *const c_char, keep: u8) -> *mut Text`; with
/// `keep` not 0 the text holds its own copy of the words. Called by `_BLIP_SET_TEXT`'s worker.
pub const TEXT_FROM_WORDS: Code = Code {
    name: "a text from words",
    rva: 0x375_E010,
    bytes: "41 56 56 57 53 48 83 EC 28 48 89 D6 48 89 CF 31 C9 BA FF FF",
};
/// A blip's name: `fn(blip, text: *const Text)`; the blip keeps a copy of the text. The function
/// both blip text natives end in.
pub const BLIP_SET_NAME: Code = Code {
    name: "a blip's name setter",
    rva: 0xC1_B770,
    bytes: "56 57 53 48 83 EC 20 8A 81 4B 01 00 00 48 89 D7 48 89 CE",
};
/// A text freed: `fn(text: *mut Text)`. What both blip text natives call after naming the blip.
pub const TEXT_FREE: Code = Code {
    name: "a text freed",
    rva: 0xC1_B950,
    bytes: "56 48 83 EC 20 31 D2 48 89 CE E8",
};

/// Every function of the title this module calls, for the check of the image file.
pub const ALL: [&Code; 4] = [&BLIP_LOOKUP, &TEXT_FROM_WORDS, &BLIP_SET_NAME, &TEXT_FREE];

/// Bytes of words a blip's name takes: the server's limit for a label.
pub const MOST_WORDS: usize = 64;
/// [`TEXT_FROM_WORDS`]'s `keep`: the text holds its own copy of the words.
const KEEP_WORDS: u8 = 1;

/// The title's text, as [`TEXT_FROM_WORDS`] fills it: its own copy of the words, and their hash.
#[repr(C)]
struct Text {
    words: *mut c_char,
    hash: u32,
}

/// Whether this game's blip name functions are where they are expected (checked once).
pub fn supported(image: &Image) -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| code::all_hold(image, &ALL))
}

/// Name the blip of script handle `handle` with these words; false when it was not tried (no
/// such function in this game, no handle) or faulted. A handle that is no live blip is left
/// alone.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn set_words(image: &Image, handle: i32, words: &str) -> bool {
    if !supported(image) || handle == 0 {
        return false;
    }
    let words = crate::ui::plain_words(words, MOST_WORDS);
    for function in ALL {
        code::first_use(function);
    }
    let lookup = image.at(BLIP_LOOKUP.rva) as usize;
    let make = image.at(TEXT_FROM_WORDS.rva) as usize;
    let name = image.at(BLIP_SET_NAME.rva) as usize;
    let free = image.at(TEXT_FREE.rva) as usize;
    let mut body = || {
        // SAFETY: the four functions were checked against their bytes and are called with what
        // `_BLIP_SET_TEXT`'s worker gives them: the lookup's null is a blip that is not there;
        // the text is the framework's, zeroed and filled by the title, and freed by it after the
        // blip copied it; the words outlive the calls.
        unsafe {
            let lookup: unsafe extern "C" fn(i32) -> *mut u8 = std::mem::transmute(lookup);
            let make: unsafe extern "C" fn(*mut Text, *const c_char, u8) -> *mut Text =
                std::mem::transmute(make);
            let name: unsafe extern "C" fn(*mut u8, *const Text) = std::mem::transmute(name);
            let free: unsafe extern "C" fn(*mut Text) = std::mem::transmute(free);
            let blip = lookup(handle);
            if blip.is_null() {
                return;
            }
            let mut text = Text {
                words: std::ptr::null_mut(),
                hash: 0,
            };
            make(&raw mut text, words.as_ptr(), KEEP_WORDS);
            name(blip, &raw const text);
            free(&raw mut text);
        }
    };
    // SAFETY: the caller's promise; the body calls only the checked functions.
    unsafe { crate::ui::under_native_lock(image, "a blip's name", &mut body) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_function_has_a_working_pattern_inside_the_image_and_its_own_place() {
        for function in ALL {
            assert!(!code::runs(function.bytes).is_empty(), "{}", function.name);
            assert!(
                function.rva + code::length(function.bytes) as u64 <= crate::image::MIN_IMAGE_SIZE,
                "{}",
                function.name
            );
            assert!(
                crate::ui::ALL.iter().all(|other| other.rva != function.rva),
                "{} is one of the game UI's",
                function.name
            );
        }
        assert_eq!(std::mem::size_of::<Text>(), 16);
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
        for function in ALL {
            let held = code::matches(function, |rva, out| {
                match code::file_bytes(&file, rva, out.len()) {
                    Some(bytes) => {
                        out.copy_from_slice(bytes);
                        true
                    }
                    None => false,
                }
            });
            assert!(
                held,
                "{} (+{:#X}) does not match",
                function.name, function.rva
            );
        }
    }
}

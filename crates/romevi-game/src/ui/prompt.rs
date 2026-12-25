// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own button prompts (the button and its words at the bottom right) with a
//! resource's words: the prompt is registered through the `_UI_PROMPT_*` natives (the client
//! does that), and its words are written with the prompt builder's plain-text setter, found by
//! the prompt's handle, under the script native lock.
//!
//! Ported from SixM (`mods/sixm/src/game_prompt.rs`, GPL-3.0-or-later); the recipe and the two
//! addresses come from VISE (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT). Both
//! functions are compared with their bytes before the first call.

use std::sync::OnceLock;

use super::code;
use super::{PROMPT_LOOKUP, PROMPT_SET_TEXT};
use crate::image::Image;

/// Bytes of words a prompt takes.
pub const MOST_WORDS: usize = 60;

/// Whether this game's prompt functions are where they are expected (checked once).
pub fn supported(image: &Image) -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| code::all_hold(image, &[&PROMPT_LOOKUP, &PROMPT_SET_TEXT]))
}

/// Write `words` into the prompt of `handle` (between `_UI_PROMPT_REGISTER_BEGIN` and `_END`).
/// False when the game has no such prompt or the functions do not match.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn set_words(image: &Image, handle: i32, words: &str) -> bool {
    if !supported(image) || handle == 0 {
        return false;
    }
    let text = super::plain_words(words, MOST_WORDS);
    code::first_use(&PROMPT_SET_TEXT);
    let lookup = image.at(PROMPT_LOOKUP.rva) as usize;
    let set_text = image.at(PROMPT_SET_TEXT.rva) as usize;
    let mut found = false;
    let mut body = || {
        // SAFETY: both functions were checked against their bytes; the prompt is the game's,
        // found by its handle; the words outlive the call (the setter copies them).
        unsafe {
            let lookup: unsafe extern "C" fn(i32) -> usize = std::mem::transmute(lookup);
            let set_text: unsafe extern "C" fn(usize, u32, *const std::ffi::c_char) =
                std::mem::transmute(set_text);
            let prompt = lookup(handle);
            if prompt == 0 {
                return;
            }
            set_text(prompt, 0, text.as_ptr());
            found = true;
        }
    };
    // SAFETY: the caller's promise; the body calls only the checked functions.
    let ran = unsafe { super::under_native_lock(image, "a button prompt's words", &mut body) };
    ran && found
}

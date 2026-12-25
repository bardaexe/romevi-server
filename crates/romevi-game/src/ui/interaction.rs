// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own world interactions (the prompt the game puts on someone or something, as
//! "Y  BUY GUMBALL") with a resource's words: the interaction is registered and granted through
//! the natives (the client does that), and its words are handed to the function that
//! `_SET_PLAYER_ACTION_PROMPT_LABEL_TEXT` gives its string to, under the script native lock.
//!
//! Ported from SixM (`mods/sixm/src/game_interaction.rs`, GPL-3.0-or-later); the recipe and the
//! address come from VISE (github.com/letilav0/VISE, Copyright (c) 2026 letilav0, MIT). The
//! function is compared with its bytes before the first call.

use std::sync::OnceLock;

use super::INTERACTION_SET_TEXT;
use super::code;
use crate::image::Image;

/// Bytes of words an interaction takes.
pub const MOST_WORDS: usize = 60;
/// The plain press interaction's kind.
pub const PLAIN: u32 = 0x8646_6347;

/// Whether this game's interaction text function is where it is expected (checked once).
pub fn supported(image: &Image) -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| code::all_hold(image, &[&INTERACTION_SET_TEXT]))
}

/// Give interaction `id` these words. The function copies them into a command queued on the
/// interaction, and does nothing for an id that is not a live interaction.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn set_words(image: &Image, id: i32, words: &str) -> bool {
    if !supported(image) || id == 0 {
        return false;
    }
    let text = super::plain_words(words, MOST_WORDS);
    code::first_use(&INTERACTION_SET_TEXT);
    let set_text = image.at(INTERACTION_SET_TEXT.rva) as usize;
    let mut body = || {
        // SAFETY: the function was checked against its bytes; it ignores an id that is not a
        // live interaction, and copies the words (which outlive the call).
        unsafe {
            let set_text: unsafe extern "C" fn(i32, *const std::ffi::c_char) =
                std::mem::transmute(set_text);
            set_text(id, text.as_ptr());
        }
    };
    // SAFETY: the caller's promise; the body calls only the checked function.
    unsafe { super::under_native_lock(image, "an interaction's words", &mut body) }
}

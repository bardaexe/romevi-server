// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own character switch on the HUD, showing characters of ours.
//!
//! It is a part of the game's `hud` page: two square tiles in the bottom right corner, a portrait in
//! each, faded in and out by the page. The page holds no person: every tile is bound to fields of one
//! object the scripts give the UI under the name `UiHudDataProvider`, in its part
//! `_characterSwitchData` ([`fields`]). A tile's portrait is a texture dictionary and a texture, both
//! free, so any picture in the game's store can be there. What is fixed is the number: the two tiles
//! are written out in the page and bound to fields of their own names, one set for each of the story's
//! two characters. There is no list and no count, so more characters than two take turns in them (the
//! caller's work).
//!
//! Under each tile the page shows a face for the temperament of the story's character, whatever value the
//! field has: [`moods`] hides it.
//!
//! The object is found by its name in the UI's table of sources ([`source`]), and each field written is
//! told to the UI as the scripts do. The story's own script would write over them every frame, so it is
//! held back first ([`story::hold`]). Nothing is called or written unless the functions, the classes
//! of both objects and the script's bytes are what this build has.

pub mod fields;
pub mod moods;
pub(crate) mod source;
pub mod story;

use crate::image::Image;
use fields::{Field, Tile, Value};

/// Why the game's switch is not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unusable {
    #[error("the game's functions for it are not the ones expected")]
    Code,
    #[error("the game's scripts have not given the HUD its data")]
    NoSource,
    #[error("the HUD's data is not laid out as expected")]
    Layout,
    #[error("the HUD's data cannot be written")]
    ReadOnly,
    #[error("a function of the game failed")]
    Faulted,
}

/// Show `tiles` (one or two, from the left) on the game's switch.
///
/// # Safety
/// On the framework's script thread, inside its scope, with the story's script held back
/// ([`story::hold`]).
pub unsafe fn show(image: &Image, tiles: &[Tile]) -> Result<(), Unusable> {
    // SAFETY: the caller's promise.
    unsafe { write(image, &fields::shown(tiles)) }
}

/// Take the game's switch down: the page fades it out.
///
/// # Safety
/// As [`show`].
pub unsafe fn hide(image: &Image) -> Result<(), Unusable> {
    // SAFETY: the caller's promise.
    unsafe { write(image, &fields::HIDDEN) }
}

/// Write those of `wanted` that differ, each told to the UI.
unsafe fn write(image: &Image, wanted: &[Field]) -> Result<(), Unusable> {
    if !source::callable(image) {
        return Err(Unusable::Code);
    }
    let handle = source::handle(image)?;
    let mut done = Err(Unusable::Faulted);
    let mut body = || {
        // The object may be moved by the scripts' collector, but not while this lock is held.
        // SAFETY: the functions were checked, and this is the lock the scripts' own calls take.
        done = unsafe { source::part(image, handle) }.and_then(|part| {
            wanted
                .iter()
                // SAFETY: the part was just found and checked, and the lock is held.
                .try_for_each(|field| unsafe { put(image, part, field) })
        });
    };
    // SAFETY: the caller's promise; the body calls only checked functions.
    let whole =
        unsafe { crate::ui::under_native_lock(image, "the HUD's character switch", &mut body) };
    if whole { done } else { Err(Unusable::Faulted) }
}

/// One field of the part at `part`, unless it is so already.
unsafe fn put(image: &Image, part: u64, field: &Field) -> Result<(), Unusable> {
    let at = part + source::OBJECT_FIELDS + field.at;
    let bytes = field.value.bytes();
    let mut now = vec![0u8; bytes.len()];
    if !image.read_into(at, &mut now) {
        return Err(Unusable::Layout);
    }
    if now == bytes {
        return Ok(());
    }
    if !crate::memory::writable(at) {
        return Err(Unusable::ReadOnly);
    }
    // SAFETY: inside the object just checked by its class, in writable memory, on the scripts' thread;
    // every field is aligned to its size. None of them is a reference the collector follows.
    unsafe {
        match field.value {
            Value::Number(value) => std::ptr::write_volatile(at as *mut i32, value),
            Value::Name(value) => std::ptr::write_volatile(at as *mut u32, value),
            Value::Key(value) => std::ptr::write_volatile(at as *mut u64, value),
            Value::Flag(value) => std::ptr::write_volatile(at as *mut u8, u8::from(value)),
        }
        source::told(image, at);
    }
    Ok(())
}

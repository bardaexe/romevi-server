// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/pause_tab.rs` (opening a screen by its id). Changed by the
// ROME VI contributors, 2026: it runs under the lock a script native would hold, from our script
// thread, where the game queues it for its UI thread.

//! Opening one of the game's screens, as its own menus do.

use super::apps;
use super::code::{OPEN_SCREEN, SCREEN_ARGUMENT, SCREEN_ARGUMENTS};
use crate::image::Image;

/// The arguments of an open-screen call.
#[repr(C, align(16))]
struct Arguments([u8; SCREEN_ARGUMENTS]);

/// Ask the game to open `screen` with `argument`, as if `source` opened it. False when the game
/// has no screens yet or the call faulted.
///
/// # Safety
/// On the framework's script thread, inside its scope; the build was checked
/// ([`super::code::supported`]).
pub unsafe fn screen(image: &Image, screen: u32, source: u32, argument: u32) -> bool {
    let Some(manager) = apps::manager(image) else {
        return false;
    };
    let mut arguments = Arguments([0; SCREEN_ARGUMENTS]);
    arguments.0[SCREEN_ARGUMENT..SCREEN_ARGUMENT + size_of::<u32>()]
        .copy_from_slice(&argument.to_le_bytes());
    let mut body = || {
        // SAFETY: the game's own call, checked by its bytes, with its manager and arguments of
        // the size it copies from; it is made for calls from other threads.
        unsafe {
            let open: unsafe extern "C" fn(u64, u32, u32, *const Arguments, u8) -> u32 =
                std::mem::transmute(image.at(OPEN_SCREEN.code.rva) as usize);
            open(manager, screen, source, &arguments, 0);
        }
    };
    // SAFETY: the caller's promise; the game's own native that opens a screen holds this lock.
    unsafe { crate::ui::under_native_lock(image, "opening a screen", &mut body) }
}

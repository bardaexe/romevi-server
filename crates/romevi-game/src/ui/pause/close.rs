// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Closing the pause menu and its pages (the map, the settings) for the player, as the game does it
//! itself when one of its screens has done what it was opened for: with a message to the manager of the
//! screens, which the game carries out on its own time.

use super::apps::{self, PAGES, PAUSE_MENU, PHASE_SHOWN};
use crate::image::Image;
use crate::ui::code::{self, Code};

/// `(manager, screen, a flag the screen itself reads, with its opener)`: close a screen. On another
/// thread than the manager's it queues a message under the manager's lock, so it can be called from any
/// (read).
const CLOSE_SCREEN: Code = Code {
    name: "closing a screen",
    rva: 0x22F_DA60,
    bytes: "56 57 48 83 EC 38 48 89 CF 48 8D 4C 24 20 E8",
};

struct Call {
    close: unsafe extern "C" fn(u64, u32, u8, u8),
    manager: u64,
    screen: u32,
}

unsafe extern "C" fn close(call: *mut std::ffi::c_void) {
    // SAFETY: a `Call` on `menus`' stack, alive through the guarded call; the function's bytes were
    // checked, and it is made for calls from other threads.
    unsafe {
        let call = &*call.cast::<Call>();
        // With the screen that opened it: a page alone would give way to the pause menu under it.
        (call.close)(call.manager, call.screen, 0, 1);
    }
}

/// Ask the game to close its pause menu and every page of it that is on screen. How many were asked to
/// go; none when nothing is open or this build does not close them so. From any thread.
pub fn menus(image: &Image) -> usize {
    if !code::all_hold(image, &[&CLOSE_SCREEN]) {
        return 0;
    }
    let Some(manager) = apps::manager(image) else {
        return 0;
    };
    let shown = |screen: &u32| {
        apps::find(image, manager, *screen).is_some_and(|app| app.phase == PHASE_SHOWN)
    };
    // The pages first: they lie over the menu.
    let open: Vec<u32> = PAGES
        .into_iter()
        .chain([PAUSE_MENU])
        .filter(shown)
        .collect();
    let address = image.at(CLOSE_SCREEN.rva) as usize;
    for &screen in &open {
        let before = crate::lock::state(image);
        let mut call = Call {
            // SAFETY: the function whose bytes were checked, with what it takes.
            close: unsafe {
                std::mem::transmute::<usize, unsafe extern "C" fn(u64, u32, u8, u8)>(address)
            },
            manager,
            screen,
        };
        // SAFETY: `call` lives through the guarded call.
        if let Err(fault) = unsafe { crate::guard::call(close, (&raw mut call).cast()) } {
            crate::natives::fault_checked(image, None, before, fault);
        }
    }
    open.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_function_has_a_pattern_inside_the_image() {
        assert!(!code::runs(CLOSE_SCREEN.bytes).is_empty());
        let end = CLOSE_SCREEN.rva + code::length(CLOSE_SCREEN.bytes) as u64;
        assert!(end <= crate::image::MIN_IMAGE_SIZE);
    }

    /// Against the image file of the supported build: `ROMEVI_GAME_IMAGE` names it (skipped without it).
    #[test]
    fn the_function_is_in_the_image_file() {
        let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
            eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
            return;
        };
        let file = std::fs::read(path).expect("the image file");
        assert!(code::matches(&CLOSE_SCREEN, |rva, out| {
            code::file_bytes(&file, rva, out.len())
                .map(|bytes| out.copy_from_slice(bytes))
                .is_some()
        }));
    }
}

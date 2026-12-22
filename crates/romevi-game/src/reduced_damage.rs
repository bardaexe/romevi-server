// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's reduced vehicle damage (`reducedPlayerVehicleDamage` in its settings): the vehicle
//! the player drives takes less damage and deforms less. On a server the server says whether it
//! applies, the same for everyone, and the player's own choice has no effect.
//!
//! The game asks one function (`+0xDBC220`), with a vehicle's handle: is a player at the wheel,
//! and is the setting on? It is the only reader of the setting in the image. Its three calls are
//! replaced: with a server's word the answer is that word, and still only for a vehicle a player
//! of this game drives, asked of the game's own two functions. The setting itself is neither read
//! nor written here. Read in the image's code; not seen in the game.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use crate::image::Image;

/// `(vehicle's handle) -> bool`: reduced damage applies to it; and the three calls to it.
pub const REDUCED: u64 = 0xDB_C220;
pub const SITES: [u64; 3] = [0xDB_C1DE, 0x18F_0607, 0x1A4_074E];
/// `(vehicle's handle) -> ped`: who is at the wheel (0: nobody). And `(ped's handle) -> bool`:
/// the ped is a player's. Both as `+0xDBC220` calls them.
pub const DRIVER: u64 = 0x4EB_3750;
pub const IS_PLAYER: u64 = 0x4E2_38F0;
/// The first bytes of both, as read in the image.
const DRIVER_BYTES: [u8; 5] = [0x48, 0x83, 0xEC, 0x28, 0xE8];
const IS_PLAYER_BYTES: [u8; 6] = [0x81, 0xE1, 0xFF, 0xFF, 0x01, 0x00];
/// An entity's handle, inside it.
const ENTITY_HANDLE: u64 = 0x9C;
/// The answer of [`install`] when the bytes above are others.
const OTHER_BYTES: i32 = -1;

/// Who says whether reduced damage applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Says {
    /// The player's own setting.
    Player = 0,
    /// The server: it does not.
    Never = 1,
    /// The server: it does.
    Always = 2,
}

static SAYS: AtomicU8 = AtomicU8::new(Says::Player as u8);
static REDUCED_AT: AtomicU64 = AtomicU64::new(0);
static DRIVER_AT: AtomicU64 = AtomicU64::new(0);
static IS_PLAYER_AT: AtomicU64 = AtomicU64::new(0);

type ByHandle<Answer> = unsafe extern "C" fn(u32) -> Answer;

/// The answer to the game: `own` is its own function's, `driven` whether a player drives the
/// vehicle; each is asked only when it counts.
fn answer(says: u8, own: impl FnOnce() -> bool, driven: impl FnOnce() -> bool) -> bool {
    if says == Says::Never as u8 {
        false
    } else if says == Says::Always as u8 {
        driven()
    } else {
        own()
    }
}

/// What the three calls reach instead of the game's function.
extern "C" fn reduced(vehicle: u32) -> u8 {
    let own = || {
        // SAFETY: set to the game's function before a call was replaced; the caller's argument.
        unsafe {
            let own: ByHandle<u8> =
                std::mem::transmute(REDUCED_AT.load(Ordering::Acquire) as usize);
            own(vehicle) != 0
        }
    };
    let driven = || {
        // SAFETY: the game's two functions, set and checked before a call was replaced, asked as
        // the game's own function asks them, on its thread; a driver it gives is a live ped.
        unsafe {
            let driver: ByHandle<u64> =
                std::mem::transmute(DRIVER_AT.load(Ordering::Acquire) as usize);
            let is_player: ByHandle<u8> =
                std::mem::transmute(IS_PLAYER_AT.load(Ordering::Acquire) as usize);
            let ped = driver(vehicle);
            ped != 0 && is_player(std::ptr::read((ped + ENTITY_HANDLE) as *const u32)) != 0
        }
    };
    answer(SAYS.load(Ordering::Relaxed), own, driven).into()
}

/// Replace the three calls. Only while the runtime is attaching the framework; once. The first
/// answer of the runtime that is not 0 (0: all replaced), or -1 without asking it when the
/// functions this needs do not start as read.
pub fn install(image: &Image) -> i32 {
    if image.read(image.at(DRIVER)) != Some(DRIVER_BYTES)
        || image.read(image.at(IS_PLAYER)) != Some(IS_PLAYER_BYTES)
    {
        return OTHER_BYTES;
    }
    REDUCED_AT.store(image.at(REDUCED), Ordering::Release);
    DRIVER_AT.store(image.at(DRIVER), Ordering::Release);
    IS_PLAYER_AT.store(image.at(IS_PLAYER), Ordering::Release);
    let codes = SITES.map(|site| {
        // SAFETY: the runtime checks the call at the site goes to the function; the replacement
        // takes its argument and gives its result.
        unsafe {
            (image.host().replace)(
                image.at(site),
                image.at(REDUCED),
                reduced as *const () as u64,
            )
        }
    });
    codes.into_iter().find(|code| *code != 0).unwrap_or(0)
}

/// Who says from now on.
pub fn set(says: Says) {
    SAYS.store(says as u8, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_s_word_replaces_the_player_s_choice() {
        for choice in [false, true] {
            let ask = |says: Says, driven: bool| answer(says as u8, || choice, || driven);
            assert_eq!(ask(Says::Player, true), choice, "the game's own");
            assert!(!ask(Says::Never, true));
            assert!(ask(Says::Always, true));
            assert!(!ask(Says::Always, false), "only what a player drives");
        }
    }

    #[test]
    fn each_site_calls_the_function() {
        /// The bytes of a `call rel32`, and each site's `rel32` as read in the image.
        const CALL_BYTES: u64 = 5;
        for (site, rel) in SITES.into_iter().zip([0x3Di64, -0xB3_43EC, -0xC8_4533]) {
            assert_eq!((site + CALL_BYTES).wrapping_add_signed(rel), REDUCED);
        }
    }
}

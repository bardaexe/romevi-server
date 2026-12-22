// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How fast vehicles use their fuel on a server: the game's own amount, times what the server
//! says.
//!
//! A vehicle keeps a list of tanks (their count at `+0xC4` and the tanks at `+0xC8` of its
//! drivetrain, 0x14 bytes each: capacity, level, lowest level, leak). A running engine takes its
//! fuel in one function, `+0x4B570(tank, amount, driver)`, which never goes below the tank's
//! lowest level; the engine's step (`+0x4B430`) and one of the game's animation events are its
//! only callers. An electric engine is the same engine with a flag (`+0xED`), so its charge goes
//! the same way. A shot tank loses its level in `+0x4A900(tank, seconds, driver)`, called once.
//!
//! These three calls are replaced. The amount is multiplied; at 0 nothing is taken, by an engine
//! or by a leak (a leak still shows, and the tank can still burn). At 1 all three are the game's
//! own. Read in the image's code; not seen in the game.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::image::Image;

/// `(tank, amount, driver)`: an amount taken from a tank, and the two calls to it.
pub const TAKE: u64 = 0x4_B570;
pub const TAKE_SITES: [u64; 2] = [0x4_B510, 0x211_536A];
/// `(tank, seconds, driver)`: what a leak takes from a tank, and the call to it.
pub const LEAK: u64 = 0x4_A900;
pub const LEAK_SITE: u64 = 0x4_A840;

/// The game's own use.
pub const GAME_USE: f32 = 1.0;

type FromTank = unsafe extern "C" fn(u64, f32, u64);

/// How many times the game's own amount is taken, as its bits.
static USE: AtomicU32 = AtomicU32::new(GAME_USE.to_bits());
static TAKE_AT: AtomicU64 = AtomicU64::new(0);
static LEAK_AT: AtomicU64 = AtomicU64::new(0);

/// What is taken of `amount`: none when nothing is.
fn taken(amount: f32, scale: f32) -> Option<f32> {
    if scale == GAME_USE {
        Some(amount)
    } else {
        (scale > 0.0).then_some(amount * scale)
    }
}

fn scale() -> f32 {
    f32::from_bits(USE.load(Ordering::Relaxed))
}

/// What the calls that take fuel reach instead of the game's function.
extern "C" fn take(tank: u64, amount: f32, driver: u64) {
    if let Some(amount) = taken(amount, scale()) {
        // SAFETY: set to the game's function before a call was replaced; the caller's own tank
        // and driver.
        unsafe {
            let take: FromTank = std::mem::transmute(TAKE_AT.load(Ordering::Acquire) as usize);
            take(tank, amount, driver);
        }
    }
}

/// What the call that leaks reaches: a leak is as fast as the game has it, or takes nothing.
extern "C" fn leak(tank: u64, seconds: f32, driver: u64) {
    if scale() > 0.0 {
        // SAFETY: as in `take`.
        unsafe {
            let leak: FromTank = std::mem::transmute(LEAK_AT.load(Ordering::Acquire) as usize);
            leak(tank, seconds, driver);
        }
    }
}

/// Replace the three calls. Only while the runtime is attaching the framework; once. The first
/// answer of the runtime that is not 0 (0: all replaced; it refuses a site that is not a call to
/// its function).
pub fn install(image: &Image) -> i32 {
    TAKE_AT.store(image.at(TAKE), Ordering::Release);
    LEAK_AT.store(image.at(LEAK), Ordering::Release);
    let [engine, event] = TAKE_SITES;
    let calls = [
        (engine, TAKE, take as *const ()),
        (event, TAKE, take as *const ()),
        (LEAK_SITE, LEAK, leak as *const ()),
    ];
    let codes = calls.map(|(site, target, replacement)| {
        // SAFETY: the runtime checks the call at the site goes to the target; the replacement
        // takes the target's arguments, and neither gives a result.
        unsafe { (image.host().replace)(image.at(site), image.at(target), replacement as u64) }
    });
    codes.into_iter().find(|code| *code != 0).unwrap_or(0)
}

/// How many times the game's own amount vehicles use from now on; anything but a finite number
/// of 0 or more is the game's own.
pub fn set_use(scale: f32) {
    let scale = if scale.is_finite() && scale >= 0.0 {
        scale
    } else {
        GAME_USE
    };
    USE.store(scale.to_bits(), Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_amount_is_scaled_and_nothing_is_taken_at_0() {
        const AMOUNT: f32 = 0.25;
        assert_eq!(taken(AMOUNT, GAME_USE), Some(AMOUNT));
        assert_eq!(taken(AMOUNT, 2.0), Some(AMOUNT * 2.0));
        assert_eq!(taken(AMOUNT, 0.5), Some(AMOUNT / 2.0));
        assert_eq!(taken(AMOUNT, 0.0), None);
    }

    #[test]
    fn a_use_that_is_none_is_the_game_s_own() {
        for odd in [f32::NAN, f32::INFINITY, -1.0] {
            set_use(3.0);
            set_use(odd);
            assert_eq!(scale(), GAME_USE, "{odd}");
        }
    }

    #[test]
    fn each_site_calls_its_function() {
        /// The bytes of a `call rel32`, and each site's `rel32` as read in the image.
        const CALL_BYTES: u64 = 5;
        for (site, target, rel) in [
            (TAKE_SITES[0], TAKE, 0x5Bi64),
            (TAKE_SITES[1], TAKE, -0x20C_9DFF),
            (LEAK_SITE, LEAK, 0xBB),
        ] {
            assert_eq!((site + CALL_BYTES).wrapping_add_signed(rel), target);
        }
    }
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's loading screen, held: while [`held`], the game's own asks to take it down are
//! noted ([`asked`]) and swallowed, so it stays up until the framework [`release`]s it and takes
//! it down itself (`SHUTDOWN_LOADING_SCREEN`, which then passes).
//!
//! The screen comes down only through one worker ([`WORKER`], one-shot: it returns at once once
//! its byte `+0x7453F08` is set, else sets it and takes the screen down). Two calls reach it, both
//! `call rel32` (static analysis of build 1.0.2.1):
//!
//! - `SHUTDOWN_LOADING_SCREEN` (`0x7779252003E86281`, handler `+0x4462B40`) calls
//!   [`NATIVE_TARGET`], a jump to the worker, at [`NATIVE_SITE`];
//! - the first fade in (the fade helper `+0x2B1CBB0`, one-shot byte `+0x7BD5688`) calls the worker
//!   at [`FADE_SITE`].
//!
//! The worker has no other caller in the image: these two are every way down. Both are replaced or
//! neither (the bytes of both are checked first). The replacements pass the caller's registers on,
//! so the targets get what they always got. Whether everything the join needs (making the look,
//! placing the player, loading the ground) works under the held screen needs the game; the
//! framework's join hold lets it go after a limit all the same.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::image::Image;

/// The call in `SHUTDOWN_LOADING_SCREEN`'s handler (`+0x4462B40`) to [`NATIVE_TARGET`].
pub const NATIVE_SITE: u64 = 0x446_2B5A;
/// What [`NATIVE_SITE`] calls: a jump to [`WORKER`].
pub const NATIVE_TARGET: u64 = 0x5A3_6890;
/// The call to [`WORKER`] in the fade helper `+0x2B1CBB0`, on the first fade in.
pub const FADE_SITE: u64 = 0x2B1_CCF2;
/// The worker that takes the loading screen down, once.
pub const WORKER: u64 = 0x1CD_70A0;
/// The bytes at [`NATIVE_SITE`]: `call rel32` to [`NATIVE_TARGET`].
pub const NATIVE_CALL: [u8; 5] = [0xE8, 0x31, 0x3D, 0x5D, 0x01];
/// The bytes at [`FADE_SITE`]: `call rel32` to [`WORKER`].
pub const FADE_CALL: [u8; 5] = [0xE8, 0xA9, 0xA3, 0x1B, 0xFF];

/// Not 0 while the loading screen is up: all `GET_IS_LOADING_SCREEN_ACTIVE` reads (`+0x4F862D0`).
const ACTIVE: u64 = 0x745_3ED0;

/// Whether the game's loading screen is up, read from its memory; also when that cannot be read. From any
/// thread, without a native.
pub fn is_up(image: &Image) -> bool {
    image.read::<4>(image.at(ACTIVE)) != Some([0; 4])
}

/// The calls' targets: four argument registers in, `rax` out, passed on as they came.
type Down = unsafe extern "C" fn(u64, u64, u64, u64) -> u64;

/// Whether the game's asks to take the screen down are swallowed.
static HELD: AtomicBool = AtomicBool::new(false);
/// Whether the game asked while held.
static ASKED: AtomicBool = AtomicBool::new(false);
static NATIVE_TARGET_AT: AtomicU64 = AtomicU64::new(0);
static WORKER_AT: AtomicU64 = AtomicU64::new(0);

/// Whether the game asked to take its loading screen down while it was held.
pub fn asked() -> bool {
    ASKED.load(Ordering::Acquire)
}

/// Whether the loading screen is held: the game's asks are swallowed.
pub fn held() -> bool {
    HELD.load(Ordering::Acquire)
}

/// Let the game's asks through again; the framework then takes the screen down itself.
pub fn release() {
    HELD.store(false, Ordering::Release);
}

/// One call through a gate: noted and swallowed while held (answers 0), else passed to `target`.
fn gate(target: &AtomicU64, a: u64, b: u64, c: u64, d: u64) -> u64 {
    if HELD.load(Ordering::Acquire) {
        ASKED.store(true, Ordering::Release);
        return 0;
    }
    let target = target.load(Ordering::Acquire);
    // SAFETY: set to the game's target before the call was replaced (or a test's function); it
    // gets the caller's own registers.
    unsafe {
        let target: Down = std::mem::transmute(target as usize);
        target(a, b, c, d)
    }
}

/// What the call at [`NATIVE_SITE`] reaches instead of [`NATIVE_TARGET`].
extern "C" fn native_down(a: u64, b: u64, c: u64, d: u64) -> u64 {
    gate(&NATIVE_TARGET_AT, a, b, c, d)
}

/// What the call at [`FADE_SITE`] reaches instead of [`WORKER`].
extern "C" fn fade_down(a: u64, b: u64, c: u64, d: u64) -> u64 {
    gate(&WORKER_AT, a, b, c, d)
}

/// Replace both calls and hold the screen. Only while the runtime is attaching the framework;
/// once. Returns the runtime's code (0: both replaced), or -1 without asking the runtime when the
/// bytes at either site are not the expected call. When the second replace is refused, nothing
/// is held (the first passes everything through).
pub fn install(image: &Image) -> i32 {
    if image.read::<{ NATIVE_CALL.len() }>(image.at(NATIVE_SITE)) != Some(NATIVE_CALL)
        || image.read::<{ FADE_CALL.len() }>(image.at(FADE_SITE)) != Some(FADE_CALL)
    {
        return -1;
    }
    NATIVE_TARGET_AT.store(image.at(NATIVE_TARGET), Ordering::Release);
    WORKER_AT.store(image.at(WORKER), Ordering::Release);
    HELD.store(true, Ordering::Release);
    let host = image.host();
    // SAFETY: the runtime checks each call at its site goes to its target; the replacements take
    // the targets' registers and give their result, or 0 when swallowed (the callers ignore it).
    let native = unsafe {
        (host.replace)(
            image.at(NATIVE_SITE),
            image.at(NATIVE_TARGET),
            native_down as *const () as u64,
        )
    };
    if native != 0 {
        HELD.store(false, Ordering::Release);
        return native;
    }
    // SAFETY: as above.
    let fade = unsafe {
        (host.replace)(
            image.at(FADE_SITE),
            image.at(WORKER),
            fade_down as *const () as u64,
        )
    };
    if fade != 0 {
        HELD.store(false, Ordering::Release);
    }
    fade
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sites_call_their_targets() {
        for (site, call, target) in [
            (NATIVE_SITE, NATIVE_CALL, NATIVE_TARGET),
            (FADE_SITE, FADE_CALL, WORKER),
        ] {
            for offset in [site, target] {
                assert!(offset > 0x1000 && offset + 8 <= crate::image::MIN_IMAGE_SIZE);
            }
            assert_eq!(call[0], 0xE8);
            let rel = i32::from_le_bytes(call[1..].try_into().unwrap());
            assert_eq!(
                site.wrapping_add(5).wrapping_add_signed(i64::from(rel)),
                target
            );
        }
    }

    static CALLS: AtomicU64 = AtomicU64::new(0);

    extern "C" fn counted(a: u64, _: u64, _: u64, d: u64) -> u64 {
        CALLS.fetch_add(1, Ordering::AcqRel);
        a + d
    }

    #[test]
    fn held_swallows_and_notes_released_passes() {
        static TARGET: AtomicU64 = AtomicU64::new(0);
        TARGET.store(counted as *const () as u64, Ordering::Release);
        HELD.store(true, Ordering::Release);
        ASKED.store(false, Ordering::Release);
        assert_eq!(gate(&TARGET, 2, 0, 0, 3), 0);
        assert!(asked() && held());
        assert_eq!(CALLS.load(Ordering::Acquire), 0, "swallowed");
        release();
        assert!(!held());
        assert_eq!(gate(&TARGET, 2, 0, 0, 3), 5, "passed with the registers");
        assert_eq!(CALLS.load(Ordering::Acquire), 1);
    }
}

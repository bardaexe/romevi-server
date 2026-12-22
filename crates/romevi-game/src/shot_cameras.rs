// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's kill shot camera and its vehicle crash camera, never shown on a server: they take
//! the view and slow time, which one player's game may not do to a world it shares.
//!
//! Both come from one controller, whose step (`+0xC758A0`) calls a step for each kind of shot
//! once a frame: two for kill shots and one for crashes. Each step decides whether a shot starts
//! and, while one plays, carries it on. The kill shots have a second way in, the cinematic
//! camera's kill context, whose update (`+0x4196FA0`) first asks whether the context is valid.
//! (The game's crash context answers that it never is, in this build.) These four calls are
//! replaced: held off, a shot's step does not run, unless that shot is already playing, which is
//! then left to end by itself; and the kill context is not valid, on which the game puts the
//! context's own state back.
//!
//! The player's two settings for these cameras (`killShotsLevel`, `vehicleCrashShotsLevel`) are
//! neither read nor written here. Read in the image's code; not seen in the game.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::image::Image;

/// The controller's two kill shot steps, `(controller, player's ped)`, and its calls to them.
pub const KILL_STEP: u64 = 0xC7_6710;
pub const KILL_STEP_SITE: u64 = 0xC7_590A;
pub const LAST_KILL_STEP: u64 = 0xC7_6FF0;
pub const LAST_KILL_STEP_SITE: u64 = 0xC7_5920;
/// The controller's crash step, with the same arguments, and its call to it.
pub const CRASH_STEP: u64 = 0xC7_7580;
pub const CRASH_STEP_SITE: u64 = 0xC7_5936;
/// Whether a cinematic context is valid, `(context) -> bool`, and the kill context's call to it.
pub const CONTEXT_VALID: u64 = 0x419_44E0;
pub const KILL_CONTEXT_SITE: u64 = 0x419_6FAA;

/// The controller keeps 0x40 bytes a kind of shot, with the shot's flags at 0x3C; bit 2 is set
/// while a shot of that kind plays (`+0x1CA75F0` reads it).
const SHOT_BYTES: u64 = 0x40;
const SHOT_FLAGS: u64 = 0x3C;
const SHOT_PLAYS: u8 = 0b100;
/// The kinds, as the game numbers them.
const KILL_SHOT: u64 = 0;
const CRASH_SHOT: u64 = 1;

type Step = unsafe extern "C" fn(u64, u64);
type Valid = unsafe extern "C" fn(u64) -> u8;

static HELD_OFF: AtomicBool = AtomicBool::new(false);
static KILL_STEP_AT: AtomicU64 = AtomicU64::new(0);
static LAST_KILL_STEP_AT: AtomicU64 = AtomicU64::new(0);
static CRASH_STEP_AT: AtomicU64 = AtomicU64::new(0);
static CONTEXT_VALID_AT: AtomicU64 = AtomicU64::new(0);

/// Whether a shot's step runs: always in the game's own hands, and held off only while its shot
/// still plays.
fn runs(held_off: bool, flags: u8) -> bool {
    !held_off || flags & SHOT_PLAYS != 0
}

/// Run the game's step `at` for a shot of `kind`, unless it is held off.
fn step(at: &AtomicU64, kind: u64, controller: u64, ped: u64) {
    let flags = controller + kind * SHOT_BYTES + SHOT_FLAGS;
    // SAFETY: the game hands its own controller, whose flags for the kind lie inside it.
    let flags = unsafe { std::ptr::read_volatile(flags as *const u8) };
    if runs(HELD_OFF.load(Ordering::Relaxed), flags) {
        // SAFETY: set to the game's step before the call was replaced; it gets the caller's own
        // arguments.
        unsafe {
            let step: Step = std::mem::transmute(at.load(Ordering::Acquire) as usize);
            step(controller, ped);
        }
    }
}

extern "C" fn kill_step(controller: u64, ped: u64) {
    step(&KILL_STEP_AT, KILL_SHOT, controller, ped);
}

extern "C" fn last_kill_step(controller: u64, ped: u64) {
    step(&LAST_KILL_STEP_AT, KILL_SHOT, controller, ped);
}

extern "C" fn crash_step(controller: u64, ped: u64) {
    step(&CRASH_STEP_AT, CRASH_SHOT, controller, ped);
}

/// What the kill context's update is answered: not valid while held off.
extern "C" fn kill_context_valid(context: u64) -> u8 {
    if HELD_OFF.load(Ordering::Relaxed) {
        return 0;
    }
    // SAFETY: set to the game's function before the call was replaced; it gets the caller's own
    // argument.
    unsafe {
        let valid: Valid = std::mem::transmute(CONTEXT_VALID_AT.load(Ordering::Acquire) as usize);
        valid(context)
    }
}

/// Replace the four calls. Only while the runtime is attaching the framework; once. The
/// runtime's answer for each, by name (0: replaced; it refuses a site that is not a call to its
/// function).
pub fn install(image: &Image) -> [(&'static str, i32); 4] {
    let replace = |name, site, target, at: &AtomicU64, replacement: *const ()| {
        at.store(image.at(target), Ordering::Release);
        // SAFETY: the runtime checks the call at the site goes to the target; the replacement
        // takes the target's arguments and gives its result.
        let code =
            unsafe { (image.host().replace)(image.at(site), image.at(target), replacement as u64) };
        (name, code)
    };
    [
        replace(
            "kill shot",
            KILL_STEP_SITE,
            KILL_STEP,
            &KILL_STEP_AT,
            kill_step as *const (),
        ),
        replace(
            "last kill shot",
            LAST_KILL_STEP_SITE,
            LAST_KILL_STEP,
            &LAST_KILL_STEP_AT,
            last_kill_step as *const (),
        ),
        replace(
            "vehicle crash shot",
            CRASH_STEP_SITE,
            CRASH_STEP,
            &CRASH_STEP_AT,
            crash_step as *const (),
        ),
        replace(
            "kill context",
            KILL_CONTEXT_SITE,
            CONTEXT_VALID,
            &CONTEXT_VALID_AT,
            kill_context_valid as *const (),
        ),
    ]
}

/// Whether the two cameras are held off from now on; false: the game's own, by the player's
/// settings.
pub fn hold_off(held_off: bool) {
    HELD_OFF.store(held_off, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_off_shot_only_runs_to_its_end() {
        assert!(runs(false, 0) && runs(false, SHOT_PLAYS));
        assert!(!runs(true, 0));
        assert!(!runs(true, !SHOT_PLAYS), "its other flags start nothing");
        assert!(runs(true, SHOT_PLAYS), "one that plays is let end");
    }

    #[test]
    fn each_site_calls_its_function() {
        /// The bytes of a `call rel32`, and each site's `rel32` as read in the image.
        const CALL_BYTES: u64 = 5;
        for (site, target, rel) in [
            (KILL_STEP_SITE, KILL_STEP, 0x0E01i64),
            (LAST_KILL_STEP_SITE, LAST_KILL_STEP, 0x16CB),
            (CRASH_STEP_SITE, CRASH_STEP, 0x1C45),
            (KILL_CONTEXT_SITE, CONTEXT_VALID, -0x2ACF),
        ] {
            assert_eq!((site + CALL_BYTES).wrapping_add_signed(rel), target);
            assert!(site + CALL_BYTES <= crate::image::MIN_IMAGE_SIZE);
        }
    }
}

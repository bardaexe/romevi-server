// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The phone the player's game gives them. The title's function behind
//! `_GET_MOBILE_PHONE_MODEL_FOR_PED` ([`PICK`], `fn(out: *mut u64, ped) -> usize`) picks one of
//! its phones each time it is asked, another nearly every frame, the phone away or out; so each
//! time the phone comes out it may be another. A phone may be pinned ([`pin`]): the detour of
//! that function answers it for the player's own ped and leaves every other ped's alone.
//!
//! The player's ped is the one the title passes when the native is asked about the player while
//! [`probe`] runs: the client asks once a frame while a phone is pinned, so a new character or
//! model is followed. The caller checks a model is one of the game's phones before pinning it.
//!
//! Closely derived from FasterMP's `mods/sixm/src/phone_model.rs` (commit `00858e16`): the
//! function's offset and first bytes, and the answer of the pinned model for the probed ped.
//! Changed: the detour goes in at attach with the phone's other hooks (not at the first pin),
//! the model check and the other players' models are the client's, and the names are ROME VI's.
//! The offset and the picker's behaviour need checking in the game.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::callhook;
use crate::image::Image;
use crate::ui::code::{self, Code};

/// The phone model picker behind `_GET_MOBILE_PHONE_MODEL_FOR_PED` (FasterMP's
/// `phone_model.rs`): its first [`MOVED`] bytes (`push rsi; push rdi; sub rsp, 38h`) go to the
/// trampoline, `mov rdi, rdx` after them is only compared.
const PICK: Code = Code {
    name: "the phone model picker",
    rva: 0xE2_9260,
    bytes: "56 57 48 83 EC 38 48 89 D7",
};
/// The whole position-independent instructions at the picker's entry that move.
const MOVED: usize = 6;

/// Where the detoured picker goes on.
static PICK_TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
/// Whether [`install`] placed the detour.
static HOOKED: AtomicBool = AtomicBool::new(false);
/// The pinned model, 0 for none.
static PINNED: AtomicU64 = AtomicU64::new(0);
/// The player's ped as the title passes it (its address), 0 until a probe found it.
static PLAYER: AtomicUsize = AtomicUsize::new(0);
/// Whether a probe is asking now: the ped the picker is asked about is the player's.
static PROBING: AtomicBool = AtomicBool::new(false);

extern "system" fn on_pick(out: *mut u64, ped: usize) -> usize {
    // SAFETY: set before the entry was changed; the title's own function, its arguments passed on.
    let go: extern "system" fn(*mut u64, usize) -> usize =
        unsafe { std::mem::transmute(PICK_TRAMPOLINE.load(Ordering::Acquire)) };
    let answer = go(out, ped);
    if PROBING.load(Ordering::Acquire) {
        PLAYER.store(ped, Ordering::Release);
    }
    let pinned = PINNED.load(Ordering::Acquire);
    if pinned != 0 && ped != 0 && !out.is_null() && ped == PLAYER.load(Ordering::Acquire) {
        // SAFETY: the title's own answer slot, just written by it.
        unsafe { out.write_unaligned(pinned) };
    }
    answer
}

/// The picker checked and detoured. Only while the runtime attaches the framework, before any
/// game thread runs; once. Whether a phone can be pinned in this game.
pub fn install(image: &Image) -> bool {
    if HOOKED.load(Ordering::Acquire) {
        return true;
    }
    if !code::holds(image, &PICK) {
        return false;
    }
    let entry = image.at(PICK.rva) as usize;
    let replacement = on_pick as *const () as usize;
    // SAFETY: at attach, before any game thread runs; the replacement has the entry's ABI.
    match unsafe { callhook::chain_detour(entry, &moved(), replacement, &PICK_TRAMPOLINE) } {
        Ok(_) => {
            HOOKED.store(true, Ordering::Release);
            true
        }
        Err(error) => {
            tracing::warn!("phone: the player's phone cannot be pinned: {error}");
            false
        }
    }
}

/// The picker's first [`MOVED`] bytes, as its pattern gives them.
fn moved() -> Vec<u8> {
    code::runs(PICK.bytes)
        .first()
        .filter(|(offset, run)| *offset == 0 && run.len() >= MOVED)
        .map(|(_, run)| run[..MOVED].to_vec())
        .unwrap_or_default()
}

/// Whether a phone can be pinned ([`install`] placed the detour).
pub fn supported() -> bool {
    HOOKED.load(Ordering::Acquire)
}

/// Pins the player's phone to `model` (a 64-bit model key), or lets the game pick again (none).
pub fn pin(model: Option<u64>) {
    PINNED.store(model.unwrap_or(0), Ordering::Release);
    if model.is_none() {
        forget_player();
    }
}

/// The phone pinned now.
pub fn pinned() -> Option<u64> {
    Some(PINNED.load(Ordering::Acquire)).filter(|&model| model != 0)
}

/// Runs `ask`, which asks `_GET_MOBILE_PHONE_MODEL_FOR_PED` about the player's ped: the ped
/// the picker is asked about meanwhile is the player's from now.
pub fn probe(ask: impl FnOnce()) {
    PROBING.store(true, Ordering::Release);
    ask();
    PROBING.store(false, Ordering::Release);
}

/// No player to pin it for (none in the game now): no ped is answered until a probe finds one.
pub fn forget_player() {
    PLAYER.store(0, Ordering::Release);
}

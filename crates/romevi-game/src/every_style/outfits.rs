// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026.

//! Asking the game to load a street person's first outfit without making the person: that brings
//! every style of the model into the kit store. Ported from ExtendedShops' `request_outfit`
//! (`src/styles/npc_outfits.cpp`), the engine side of the outfit-from-model request, called
//! directly because the script native wraps the request in a script object:
//!
//! 1. the model's info: its outfit count at +4 and its outfits (outfit hash first) at +8;
//! 2. the outfit's id: a 12-byte request that only names the outfit;
//! 3. the request load: the game takes the request (every outfit load ends here) and answers it.
//!
//! The request is given back with the script native that releases an outfit request (the client
//! calls it by name). Addresses and first bytes from ExtendedShops, for build 1.0.2.1; every one is
//! checked before the first call.

use std::sync::OnceLock;

use crate::image::Image;
use crate::ui::code::{Code, all_hold};

/// A model's info: `fn(model) -> info` (ExtendedShops `kModelInfoRva`, `kModelInfoCode`).
pub const MODEL_INFO: Code = Code {
    name: "a model's outfits",
    rva: 0xFB_4C70,
    bytes: "56 57 53 48 83 EC 20 48 8B 3D",
};

/// An outfit's id: `fn(out request, model, outfit) -> out` (ExtendedShops `kOutfitIdRva`,
/// `kOutfitIdCode`).
pub const OUTFIT_ID: Code = Code {
    name: "an outfit's id",
    rva: 0x279_46F0,
    bytes: "56 48 83 EC 20 48 89 CE 48 B8",
};

/// The request load: `fn(out request, request, owner, 16 zero bytes, on loaded, on failed) ->
/// out` (ExtendedShops `kRequestLoadRva`, `kRequestLoadCode`).
pub const REQUEST_LOAD: Code = Code {
    name: "an outfit request's load",
    rva: 0x7A_0E80,
    bytes: "56 57 48 83 EC 78 4C 89 C8 4C 8B 8C 24",
};

/// Every function called, in the order they are logged.
const CODES: [&Code; 3] = [&MODEL_INFO, &OUTFIT_ID, &REQUEST_LOAD];

/// The owner the game's scripts pass for an outfit request.
const OWNER: u8 = 6;
/// In a model's info: the outfit count, and the pointer to the outfits (the first word of each
/// is the outfit's hash).
const INFO_OUTFIT_COUNT: u64 = 4;
const INFO_OUTFITS: u64 = 8;
/// A callback the load takes: a 32-byte delegate, all zero for none.
const DELEGATE_BYTES: usize = 32;
/// The zero bytes the load takes before the callbacks.
const ZERO_BYTES: usize = 16;

/// An outfit request as the game hands it out: 12 bytes, two script cells.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Request {
    pub low: u64,
    pub high: u32,
}

impl Request {
    /// Whether the game named an outfit at all.
    pub fn named(&self) -> bool {
        self.low != 0 || self.high != 0
    }
}

/// Whether this game has the functions that load an outfit, as their bytes say. Logged once.
pub fn supported(image: &Image) -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let held = all_hold(image, &CODES);
        if !held {
            tracing::warn!(
                "look: this game build does not have the functions that load a street person's \
                 outfit; styles only street people wear stay out"
            );
        }
        held
    })
}

/// Ask the game to load `model`'s first outfit: what it brings stays in the kit store while the
/// request is held. The request the game took; `None` when it took none (the model's data is not
/// there yet, or this build is not supported).
///
/// # Safety
/// On the framework's script thread, inside its scope.
pub unsafe fn request(image: &Image, model: u64) -> Option<Request> {
    if !supported(image) {
        return None;
    }
    let mut taken = None;
    let mut body = || {
        // SAFETY: the title's model info (bytes checked in `supported`).
        let info = unsafe {
            let model_info: unsafe extern "C" fn(u64) -> u64 =
                std::mem::transmute(image.at(MODEL_INFO.rva) as usize);
            model_info(model)
        };
        if info == 0 {
            return;
        }
        let count = image.read_u32(info + INFO_OUTFIT_COUNT).unwrap_or(0);
        let outfits = image.read_u64(info + INFO_OUTFITS).unwrap_or(0);
        if count == 0 || outfits == 0 {
            return;
        }
        let Some(outfit) = image.read_u32(outfits) else {
            return;
        };
        let mut id = Request::default();
        let mut loading = Request::default();
        let on_loaded = [0u8; DELEGATE_BYTES];
        let on_failed = [0u8; DELEGATE_BYTES];
        let zero = [0u8; ZERO_BYTES];
        // SAFETY: the title's outfit id and request load (bytes checked), each writing one
        // request into ours; the zero bytes and the empty delegates live through the calls.
        unsafe {
            let outfit_id: unsafe extern "C" fn(*mut Request, u64, u32) -> *mut Request =
                std::mem::transmute(image.at(OUTFIT_ID.rva) as usize);
            let request_load: unsafe extern "C" fn(
                *mut Request,
                *const Request,
                u8,
                *const u8,
                *const u8,
                *const u8,
            ) -> *mut Request = std::mem::transmute(image.at(REQUEST_LOAD.rva) as usize);
            outfit_id(&raw mut id, model, outfit);
            request_load(
                &raw mut loading,
                &raw const id,
                OWNER,
                zero.as_ptr(),
                on_loaded.as_ptr(),
                on_failed.as_ptr(),
            );
        }
        if loading == id && id.named() {
            taken = Some(loading);
        }
    };
    // SAFETY: the caller's promise; the body calls only checked functions of the title.
    unsafe { crate::ui::under_native_lock(image, "loading a street person's outfit", &mut body) };
    taken
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::code::{length, runs};

    #[test]
    fn every_function_is_checked_by_the_bytes_extended_shops_checks() {
        assert_eq!(length(MODEL_INFO.bytes), 10);
        assert_eq!(length(OUTFIT_ID.bytes), 10);
        assert_eq!(length(REQUEST_LOAD.bytes), 13);
        for code in CODES {
            assert_eq!(runs(code.bytes).len(), 1, "{}: no wildcards", code.name);
        }
    }

    #[test]
    fn a_request_is_the_twelve_bytes_the_game_writes() {
        assert_eq!(std::mem::offset_of!(Request, high), 8);
        assert!(!Request::default().named());
        assert!(Request { low: 0, high: 1 }.named());
    }
}

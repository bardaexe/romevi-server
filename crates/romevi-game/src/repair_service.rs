// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The Repair row of the game's gas stations: offered or not. On a server it follows the game
//! system `vehicle_repair_service`; off a server, and until the server's word, it is offered.
//!
//! The station's menu asks `_ITEMDATABASE_IS_KEY_VALID` (handler `+0x3E8E030`) whether the item
//! key of its Repair, [`REPAIR_ITEM`], is valid, and offers the row only then. The handler asks
//! the item database's check [`KEY_VALID`] (`+0x20A0480`, which starts with `mov edx, ecx`: the
//! key is `ecx`, `docs/design/NATIVES-TRACED.md` batch 43) with a `call rel32` at [`SITE`]. That
//! call is replaced: while the row is not offered the answer for [`REPAIR_ITEM`] is 0 ("not
//! valid"); every other key, and every key while it is offered, gets the game's own answer, asked
//! with the caller's registers.
//!
//! **Needs a check in the game before it is relied on:** the place of the call, [`SITE`], and
//! its bytes, [`CALL`], are a lead, not a reading. [`CALL`] is computed as the `call rel32` from
//! [`SITE`] to [`KEY_VALID`]; nobody read the five bytes at `+0x3E8E056` in an image. Whether the
//! station's menu is the only caller of the native for this key, and whether "not valid" leaves
//! the row out rather than greyed, is not seen either. The call is replaced only when exactly
//! those bytes are there; on any others nothing is patched, and while the row is not to be
//! offered this game does not start the stations' shop service at all
//! ([`stations_kept_closed`], `crate::gas_probe`), which the client says in its log.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::image::Image;

/// `_ITEMDATABASE_IS_KEY_VALID`'s handler and its check of an item key: `(key in ecx) -> bool`.
pub const HANDLER: u64 = 0x3E8_E030;
pub const KEY_VALID: u64 = 0x20A_0480;
/// The handler's call to [`KEY_VALID`]: computed, not read (see the module's header).
pub const SITE: u64 = 0x3E8_E056;
/// The bytes expected at [`SITE`]: `call rel32` to [`KEY_VALID`].
pub const CALL: [u8; 5] = [0xE8, 0x25, 0x24, 0x21, 0xFE];
/// The item key of the stations' Repair, as the station's menu asks for it.
pub const REPAIR_ITEM: u32 = 0xC038_1474;
/// The answer of [`install`] when the bytes at [`SITE`] are others.
const OTHER_BYTES: i32 = -1;

/// Whether the row is offered now.
static OFFERED: AtomicBool = AtomicBool::new(true);
/// The game's check, once the call to it was replaced; 0 before.
static KEY_VALID_AT: AtomicU64 = AtomicU64::new(0);

/// The check: `(key, rdx, r8, r9)` -> its answer. Only `ecx` is the check's argument; the other
/// registers are passed on as they came.
type Check = unsafe extern "C" fn(u64, u64, u64, u64) -> u64;

/// Whether the answer for `key` is "not valid" whatever the game says.
fn hidden(offered: bool, key: u32) -> bool {
    !offered && key == REPAIR_ITEM
}

/// What the call at [`SITE`] reaches instead of the check.
extern "C" fn key_valid(key: u64, rdx: u64, r8: u64, r9: u64) -> u64 {
    // The key is `ecx`: the upper half is not part of it.
    if hidden(OFFERED.load(Ordering::Relaxed), key as u32) {
        return 0;
    }
    // SAFETY: set to the game's check before the call was replaced; it gets the caller's own
    // registers and gives its own answer back whole.
    unsafe {
        let check: Check = std::mem::transmute(KEY_VALID_AT.load(Ordering::Acquire) as usize);
        check(key, rdx, r8, r9)
    }
}

/// Replace the call. Only while the runtime is attaching the framework; once. The runtime's code
/// (0: replaced), or -1 without asking it when the bytes at [`SITE`] are not [`CALL`].
pub fn install(image: &Image) -> i32 {
    if image.read::<{ CALL.len() }>(image.at(SITE)) != Some(CALL) {
        return OTHER_BYTES;
    }
    KEY_VALID_AT.store(image.at(KEY_VALID), Ordering::Release);
    // SAFETY: the runtime checks the call at the site goes to the check; the replacement takes
    // the check's registers and gives its answer, or 0 (not valid) for the hidden key.
    let code = unsafe {
        (image.host().replace)(
            image.at(SITE),
            image.at(KEY_VALID),
            key_valid as *const () as u64,
        )
    };
    if code != 0 {
        KEY_VALID_AT.store(0, Ordering::Release);
    }
    code
}

/// Whether the call goes to [`key_valid`]: it was replaced.
pub fn installed() -> bool {
    KEY_VALID_AT.load(Ordering::Acquire) != 0
}

/// Whether the row is offered from now on.
pub fn set(offered: bool) {
    OFFERED.store(offered, Ordering::Relaxed);
}

/// Whether the stations' shop service is kept from starting in this game: the row is not to be
/// offered, and this build's call could not be replaced to leave it out.
pub fn stations_kept_closed() -> bool {
    closed(OFFERED.load(Ordering::Relaxed), installed())
}

fn closed(offered: bool, installed: bool) -> bool {
    !offered && !installed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_calls_the_check_inside_the_handler() {
        /// The bytes of a `call rel32`, and the longest a native's handler here runs.
        const CALL_BYTES: u64 = 5;
        const HANDLER_LONGEST: u64 = 0x100;
        for offset in [SITE, KEY_VALID, HANDLER] {
            assert!(offset > 0x1000 && offset + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
        assert!((HANDLER..HANDLER + HANDLER_LONGEST).contains(&SITE));
        assert_eq!(CALL[0], 0xE8);
        let rel = i32::from_le_bytes(CALL[1..].try_into().unwrap());
        assert_eq!(
            (SITE + CALL_BYTES).wrapping_add_signed(i64::from(rel)),
            KEY_VALID
        );
    }

    #[test]
    fn only_the_repair_is_not_valid_and_only_while_it_is_not_offered() {
        assert!(hidden(false, REPAIR_ITEM));
        assert!(!hidden(true, REPAIR_ITEM));
        assert!(!hidden(false, REPAIR_ITEM ^ 1));
    }

    #[test]
    fn a_build_whose_call_is_not_replaced_keeps_its_stations_closed_only_while_off() {
        assert!(closed(false, false));
        assert!(!closed(true, false));
        assert!(!closed(false, true));
        assert!(!installed(), "nothing is replaced without the game");
        assert!(!stations_kept_closed(), "offered until a server says");
    }
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Derived from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/online/native_settings.rs` (which function makes a row from a setting,
// and the reference it takes). Changed by the ROME VI contributors, 2026: no row is made here; the
// call that asks for one is answered with none for the settings a server decides.

//! Rows of the game's Settings screen left out while the player is on a server, because the
//! server decides what they set.
//!
//! The screen's builder (`+0x239DEB0`) goes through every setting of a tab and asks one function
//! for the setting's row (`+0x23A1050`, its only call). A setting with no row is an answer the
//! builder knows: it goes on with the next. So for the settings in [`LEFT_OUT`] it is answered
//! that there is none, and no row is taken from the game's pool. The settings keep their values,
//! and the rows are back the next time the tab is built off a server. Read in the image's code;
//! not seen in the game.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::image::Image;

/// `(&reference) -> row`: a setting's row (0: none), and the builder's call to it.
pub const MAKE_ROW: u64 = 0x23A_1050;
pub const MAKE_ROW_SITE: u64 = 0x239_DFFF;

/// The settings left out, by the hash of the field's name in the game's settings:
/// `reducedPlayerVehicleDamage`, `killShotsLevel` and `vehicleCrashShotsLevel`.
pub const LEFT_OUT: [u32; 3] = [0x336B_85D4, 0xB537_4DF3, 0xACB7_D548];

/// In a reference: the field. In the field: its description, whose name hash is at 0x18.
const FIELD_DESCRIPTION: u64 = 0x08;
const DESCRIPTION_NAME: u64 = 0x18;

type MakeRow = unsafe extern "C" fn(u64) -> u64;

static LEAVE_OUT: AtomicBool = AtomicBool::new(false);
static MAKE_ROW_AT: AtomicU64 = AtomicU64::new(0);

/// The name hash of the setting `reference` leads to, read through `word` (8 bytes) and `half`
/// (4 bytes); none when it leads nowhere.
fn name(
    reference: u64,
    word: impl Fn(u64) -> Option<u64>,
    half: impl Fn(u64) -> Option<u32>,
) -> Option<u32> {
    let field = word(reference).filter(|field| *field != 0)?;
    let description = word(field + FIELD_DESCRIPTION).filter(|at| *at != 0)?;
    half(description + DESCRIPTION_NAME)
}

/// Whether the builder is told there is no row for the setting at `reference`.
fn left_out(reference: u64) -> bool {
    if !LEAVE_OUT.load(Ordering::Relaxed) {
        return false;
    }
    let Some(image) = Image::get() else {
        return false;
    };
    name(reference, |at| image.read_u64(at), |at| image.read_u32(at))
        .is_some_and(|name| LEFT_OUT.contains(&name))
}

/// What the builder's call reaches instead of the game's function.
extern "C" fn make_row(reference: u64) -> u64 {
    if left_out(reference) {
        return 0;
    }
    // SAFETY: set to the game's function before the call was replaced; the caller's argument.
    unsafe {
        let make: MakeRow = std::mem::transmute(MAKE_ROW_AT.load(Ordering::Acquire) as usize);
        make(reference)
    }
}

/// Replace the builder's call. Only while the runtime is attaching the framework; once. The
/// runtime's answer (0: replaced; it refuses a site that is not a call to the function).
pub fn install(image: &Image) -> i32 {
    MAKE_ROW_AT.store(image.at(MAKE_ROW), Ordering::Release);
    // SAFETY: the runtime checks the call at the site goes to the function; the replacement
    // takes its argument and gives its result, or 0, which the builder takes as no row.
    unsafe {
        (image.host().replace)(
            image.at(MAKE_ROW_SITE),
            image.at(MAKE_ROW),
            make_row as *const () as u64,
        )
    }
}

/// Whether the rows are left out of the tabs built from now on.
pub fn leave_out(on: bool) {
    LEAVE_OUT.store(on, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const REFERENCE: u64 = 0x1000;
    const FIELD: u64 = 0x2000;
    const DESCRIPTION: u64 = 0x3001;

    fn read(words: &[(u64, u64)], halves: &[(u64, u32)]) -> Option<u32> {
        let words: BTreeMap<_, _> = words.iter().copied().collect();
        let halves: BTreeMap<_, _> = halves.iter().copied().collect();
        name(
            REFERENCE,
            |at| words.get(&at).copied(),
            |at| halves.get(&at).copied(),
        )
    }

    #[test]
    fn a_reference_leads_to_its_setting_s_name() {
        let words = [(REFERENCE, FIELD), (FIELD + FIELD_DESCRIPTION, DESCRIPTION)];
        let halves = [(DESCRIPTION + DESCRIPTION_NAME, LEFT_OUT[0])];
        assert_eq!(read(&words, &halves), Some(LEFT_OUT[0]));
        assert_eq!(read(&words, &[]), None);
        assert_eq!(read(&words[..1], &halves), None);
        assert_eq!(read(&[(REFERENCE, 0)], &halves), None, "a row of no field");
    }

    #[test]
    fn off_a_server_every_row_is_the_game_s() {
        assert!(!left_out(REFERENCE));
    }

    #[test]
    fn the_site_calls_the_function() {
        /// The bytes of a `call rel32`, and the site's `rel32` as read in the image.
        const CALL_BYTES: u64 = 5;
        const REL: u64 = 0x304C;
        assert_eq!(MAKE_ROW_SITE + CALL_BYTES + REL, MAKE_ROW);
    }
}

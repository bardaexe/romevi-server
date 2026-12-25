// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`place.rs`,
// `patch.rs`) through `near_calls.rs`.

//! More places for archetype files (`.ztyp`) in the game's table of them.
//!
//! The table (`MapTypesStore`, title+0x7C21AC8) has as many places as the game's own list of
//! sizes says: 7,500, of which its own files take about 6,300. The game stops when a file finds
//! no place. The table can't grow later, as its places are a range of streaming indexes with
//! other tables' behind it, but everything is sized while the game starts, from one number: its set-up
//! ([`SET_UP`]) looks the size up by the table's name ([`LOOKUP`]) and gives the answer to its
//! places, its name index and its count; the next table's range begins at this one's end, and
//! the arrays for all indexes are made after the last table, from the sum
//! (`docs/design/GAME-MODELS.md`, "The table of archetype files").
//!
//! So that one call goes to a stub that asks the same and adds [`MORE_PLACES`]. It goes in at
//! attach, before the title's first instruction. It is left out when the set-up or the lookup is
//! not this build's byte for byte, or when the table was set up already. A game started for the
//! story, as a mod, places no guard at all: it keeps its 7,500 places, and a full table refuses a
//! server's file (`crate::stream::NO_ROOM`) until the game is started into a server.
//!
//! How high it may go: a place's number and a streaming index are kept in 22 bits everywhere
//! (4,194,303), and the game's tables together have 1,371,604. The stub adds as many places as one
//! server may stream files, for about 34 bytes each.

use super::near_calls::{self, CALL_LEN, Found};
use super::patch::Read;
use super::place::{self, NOT_EXPECTED, Outcome};

/// The guard's name in the log.
pub(crate) const NAME: &str = "places for archetype files";

/// How many more places the table gets: the most files one server may stream (the protocol's
/// `MAX_ASSET_FILES`), so all of them fit even if each is an archetype file.
pub const MORE_PLACES: u32 = 16_384;

/// The table's set-up, run once while the game starts.
pub(crate) const SET_UP: usize = 0x5B7_8F40;
/// The size of a table by its name's hash (`rcx` the game's list, `edx` its length, `r8d` the
/// hash, `r9d` the answer without an entry).
pub(crate) const LOOKUP: usize = 0x50C_EF40;
/// Where the set-up calls [`LOOKUP`].
pub(crate) const CALL_AT: usize = 0x5B7_8F97;
/// Whether the set-up has run (a byte; it looks and sets it itself).
pub(crate) const IS_SET_UP: usize = 0x7C2_1B70;

/// The set-up's bytes, whole, with [`CALL_AT`]'s call in them.
pub(crate) const SET_UP_BYTES: [u8; 148] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x80, 0x3D, 0x23, 0x8C, 0x0A, 0x02, 0x00, 0x75, 0x7E, 0x48,
    0x8B, 0x05, 0x8A, 0x8B, 0x0A, 0x02, 0x48, 0x8D, 0x15, 0x5E, 0x42, 0xC1, 0x00, 0x48, 0x8B, 0x3D,
    0x8C, 0x5F, 0x04, 0x05, 0x8B, 0x35, 0x6E, 0x8B, 0x0A, 0x02, 0x48, 0x8D, 0x0D, 0x6F, 0x8B, 0x0A,
    0x02, 0x48, 0x85, 0xC0, 0x48, 0x0F, 0x45, 0xD0, 0x80, 0x3D, 0x70, 0x8B, 0x0A, 0x02, 0x00, 0x48,
    0x0F, 0x49, 0xCA, 0x31, 0xD2, 0xE8, 0x46, 0x92, 0x44, 0xFF, 0x48, 0x8B, 0x4F, 0x08, 0x8B, 0x57,
    0x10, 0x41, 0x89, 0xC0, 0x41, 0x89, 0xF1, 0xE8, 0xA4, 0x5F, 0x55, 0xFF, 0x48, 0x8D, 0x0D, 0x5D,
    0x8B, 0x0A, 0x02, 0x89, 0xC2, 0x41, 0xB8, 0x10, 0x00, 0x00, 0x00, 0x89, 0xC6, 0xE8, 0x3E, 0x7F,
    0x9C, 0xFF, 0x48, 0x8D, 0x0D, 0x8F, 0x8B, 0x0A, 0x02, 0x89, 0xF2, 0xE8, 0xA0, 0xFC, 0x04, 0xFC,
    0x89, 0x35, 0x12, 0x8B, 0x0A, 0x02, 0xC6, 0x05, 0xA3, 0x8B, 0x0A, 0x02, 0x01, 0x48, 0x83, 0xC4,
    0x28, 0x5F, 0x5E, 0xC3,
];
/// The lookup's bytes, whole.
pub(crate) const LOOKUP_BYTES: [u8; 50] = [
    0x85, 0xD2, 0x74, 0x2A, 0x41, 0x89, 0xD2, 0x44, 0x89, 0xC0, 0x31, 0xD2, 0x41, 0xF7, 0xF2, 0x48,
    0x8B, 0x04, 0xD1, 0x48, 0x85, 0xC0, 0x74, 0x16, 0x44, 0x39, 0x00, 0x74, 0x06, 0x48, 0x8B, 0x40,
    0x08, 0xEB, 0xF0, 0x8B, 0x40, 0x04, 0x83, 0xF8, 0xFF, 0x74, 0x03, 0x41, 0x89, 0xC1, 0x44, 0x89,
    0xC8, 0xC3,
];

/// Instead of the call to `lookup`: the same answer and [`MORE_PLACES`] more.
pub(crate) fn with_more_places(lookup: usize) -> Vec<u8> {
    // sub rsp,28h; mov rax,lookup
    let mut code = vec![0x48, 0x83, 0xEC, 0x28, 0x48, 0xB8];
    code.extend_from_slice(&(lookup as u64).to_le_bytes());
    // call rax; add eax,MORE_PLACES
    code.extend_from_slice(&[0xFF, 0xD0, 0x05]);
    code.extend_from_slice(&MORE_PLACES.to_le_bytes());
    // add rsp,28h; ret
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x28, 0xC3]);
    code
}

/// Puts the stub in for the title at `base`.
pub(crate) fn install(base: usize, read: Read<'_>) -> Outcome {
    let call = CALL_AT - SET_UP;
    let now = place::code(read, base + SET_UP, SET_UP_BYTES.len());
    let holds = now.len() == SET_UP_BYTES.len()
        && now[..call] == SET_UP_BYTES[..call]
        && now[call + CALL_LEN..] == SET_UP_BYTES[call + CALL_LEN..]
        && place::code(read, base + LOOKUP, LOOKUP_BYTES.len()) == LOOKUP_BYTES;
    if !holds {
        return Outcome::Skipped(NOT_EXPECTED);
    }
    let stub = with_more_places(base + LOOKUP);
    match near_calls::found(read, base + CALL_AT, base + LOOKUP, &stub) {
        Found::Guarded => Outcome::AlreadyIn,
        Found::Refused(why) => Outcome::Skipped(why),
        Found::Original if place::code(read, base + IS_SET_UP, 1) != [0] => {
            Outcome::Skipped("the game has set the table up already")
        }
        Found::Original => match near_calls::place_near(&stub, base) {
            Ok(placed) => near_calls::redirect(read, base + CALL_AT, placed),
            Err(why) => Outcome::Skipped(why),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::super::code::JUMP_LEN;
    use super::*;

    /// A title at base 0 of the set-up, the lookup and the flag.
    fn title(set_up: Vec<u8>, is_set_up: u8) -> impl Fn(usize, &mut [u8]) -> bool {
        let parts = [
            (SET_UP, set_up),
            (LOOKUP, LOOKUP_BYTES.to_vec()),
            (IS_SET_UP, vec![is_set_up]),
        ];
        move |at: usize, out: &mut [u8]| {
            let found = parts.iter().find_map(|(start, bytes)| {
                let from = at.checked_sub(*start)?;
                bytes.get(from..from + out.len())
            });
            found.is_some_and(|bytes| {
                out.copy_from_slice(bytes);
                true
            })
        }
    }

    #[test]
    fn the_set_up_s_call_goes_to_the_lookup() {
        let call = &SET_UP_BYTES[CALL_AT - SET_UP..];
        assert_eq!(near_calls::call_target(CALL_AT, call), Some(LOOKUP));
        // Its first look at the flag: cmp byte ptr [rip+...], 0.
        let flag = i32::from_le_bytes(SET_UP_BYTES[8..12].try_into().unwrap());
        assert_eq!(SET_UP + 13 + flag as usize, IS_SET_UP);
        assert!(with_more_places(LOOKUP).len() > JUMP_LEN);
    }

    #[test]
    fn nothing_goes_in_on_another_build_or_when_the_table_is_there() {
        let mut other = SET_UP_BYTES.to_vec();
        other[100] ^= 1;
        let refused = Outcome::Skipped(NOT_EXPECTED);
        assert_eq!(install(0, &title(other, 0)), refused);
        // Another hook has the call.
        let mut hooked = SET_UP_BYTES.to_vec();
        hooked[CALL_AT - SET_UP + 1] ^= 1;
        assert_eq!(install(0, &title(hooked, 0)), refused);
        let late = install(0, &title(SET_UP_BYTES.to_vec(), 1));
        assert_eq!(
            late,
            Outcome::Skipped("the game has set the table up already")
        );
    }

    /// The bytes against the image file of the supported build: set `ROMEVI_GAME_IMAGE` to its
    /// path to run this check (it is skipped without it, as in CI).
    #[test]
    fn the_bytes_are_the_image_file_s() {
        let Some(path) = std::env::var_os("ROMEVI_GAME_IMAGE") else {
            eprintln!("ROMEVI_GAME_IMAGE is not set: the image file check is skipped");
            return;
        };
        let file = std::fs::read(&path).expect("the image file named by ROMEVI_GAME_IMAGE");
        let bytes = |rva: usize, len| crate::ui::code::file_bytes(&file, rva as u64, len);
        assert_eq!(bytes(SET_UP, SET_UP_BYTES.len()), Some(&SET_UP_BYTES[..]));
        assert_eq!(bytes(LOOKUP, LOOKUP_BYTES.len()), Some(&LOOKUP_BYTES[..]));
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn the_stub_asks_with_the_same_arguments_and_adds_the_places() {
        extern "system" fn lookup(list: u64, length: u32, hash: u32, default: u32) -> u32 {
            assert_eq!((list, length, hash), (0x1234_5678_9ABC, 1_627, 0xB441_9501));
            default
        }
        let stub = with_more_places(lookup as *const () as usize);
        let at = near_calls::place_near(&stub, lookup as *const () as usize).unwrap();
        // SAFETY: the stub just placed; it calls `lookup` with its own arguments.
        let sum = unsafe {
            let stub: extern "system" fn(u64, u32, u32, u32) -> u32 = std::mem::transmute(at);
            stub(0x1234_5678_9ABC, 1_627, 0xB441_9501, 7_500)
        };
        assert_eq!(sum, 7_500 + MORE_PLACES);
    }
}

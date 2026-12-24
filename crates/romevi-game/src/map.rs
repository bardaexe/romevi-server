// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pause map's "Explore Leonida" entry: the game's fallback when the story offers nothing.
//!
//! The story's map library (program [`LIBRARY`], imported only by `story000`) has one
//! function that asks the story how many objectives it offers: more than none, it returns; none,
//! it builds a single fallback entry (the game's text "Explore Leonida", with a blip). In free
//! roam the story never offers anything, so the map always shows that entry. The branch that
//! decides, `brz_short` at code offset [`SITE`], jumps over the function's `return` to the
//! building part when the count is zero. Pointed at the `return` instead (its operand 3 made 1),
//! both ways return and the entry is never built ([`Patch::Removed`]); put back, the game's
//! own behaviour returns ([`Patch::Game`]). The program is found by [`Library::code`].
//!
//! Nothing is written unless every check passes: the store's layout, the program's type, hash
//! and code length, and the nine bytes around the branch being exactly the game's or exactly
//! ours, in memory that may be written. Anything else is [`Patch::Unknown`] and left alone.

use crate::image::Image;
use crate::script::program::{Library, encode_opcode, encode_operand};
#[cfg(test)]
use crate::script::program::{decode_opcode, decode_operand};

pub use crate::script::program::Missing;

/// The story's map library.
pub const LIBRARY: Library = Library {
    hash: 0x0E8E_47D1,
    code_length: 0x44_C5CF,
};
/// The `brz_short` that decides, in code offsets.
pub const SITE: u32 = 0x13_766D;
/// The checked window starts two instructions before it (`push_0`, `cgt_i32`) and ends with the
/// `return` after it.
pub const WINDOW_START: u32 = SITE - 4;
pub const WINDOW: usize = 9;

/// The VM's opcodes in the window.
const PUSH_0: u16 = 33;
const CGT_I32: u16 = 205;
const BRZ_SHORT: u16 = 160;
const RETURN: u16 = 144;
/// The branch's operand: the game's (over the `return`), and ours (onto it).
const GAME_REL: u8 = 3;
const REMOVED_REL: u8 = 1;

/// The window with the branch's operand `rel`.
pub const fn window(rel: u8) -> [u8; WINDOW] {
    let push = encode_opcode(PUSH_0);
    let compare = encode_opcode(CGT_I32);
    let branch = encode_opcode(BRZ_SHORT);
    let leave = encode_opcode(RETURN);
    [
        push[0],
        push[1],
        compare[0],
        compare[1],
        branch[0],
        branch[1],
        encode_operand(rel, 0),
        leave[0],
        leave[1],
    ]
}

/// The window as the game has it, and with the entry removed.
pub const GAME: [u8; WINDOW] = window(GAME_REL);
pub const REMOVED: [u8; WINDOW] = window(REMOVED_REL);
/// The one byte that differs, within the window.
pub const OPERAND_AT: usize = 6;

/// The state of the branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patch {
    /// The game's own: the entry is built when the story offers nothing.
    Game,
    /// Ours: the entry is never built.
    Removed,
    /// Not what either should be: left alone.
    Unknown,
}

/// What the window's bytes say.
pub fn state(bytes: &[u8; WINDOW]) -> Patch {
    if *bytes == GAME {
        Patch::Game
    } else if *bytes == REMOVED {
        Patch::Removed
    } else {
        Patch::Unknown
    }
}

/// The byte to write for `want`, if the window is in a state it can go from.
pub fn change(bytes: &[u8; WINDOW], want: Patch) -> Option<u8> {
    match (state(bytes), want) {
        (Patch::Unknown, _) | (_, Patch::Unknown) => None,
        (Patch::Game, Patch::Removed) => Some(REMOVED[OPERAND_AT]),
        (Patch::Removed, Patch::Game) => Some(GAME[OPERAND_AT]),
        _ => None,
    }
}

/// What [`apply`] found or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The branch already was as wanted.
    Already(Patch),
    /// Changed to the state wanted.
    Changed(Patch),
    /// The library is not there now (not loaded yet).
    Missing(Missing),
    /// The bytes are neither the game's nor ours: nothing written.
    Unexpected([u8; WINDOW]),
    /// The memory cannot be written: nothing written.
    ReadOnly,
}

/// Put the branch in state `want` (`Game` or `Removed`), if every check passes.
///
/// # Safety
/// On the game's main thread, where the game's scripts run, so no script is inside the function
/// while its byte changes.
pub unsafe fn apply(image: &Image, want: Patch) -> Applied {
    let code = match LIBRARY.code(image) {
        Ok(code) => code,
        Err(missing) => return Applied::Missing(missing),
    };
    let at = code + u64::from(WINDOW_START);
    let Some(bytes) = image.read::<WINDOW>(at) else {
        return Applied::Missing(Missing::Program);
    };
    if state(&bytes) == want {
        return Applied::Already(want);
    }
    let Some(byte) = change(&bytes, want) else {
        return Applied::Unexpected(bytes);
    };
    let target = at + OPERAND_AT as u64;
    if !crate::memory::writable(target) {
        return Applied::ReadOnly;
    }
    // SAFETY: the address was just read as the branch's operand of the program the store holds,
    // in committed writable memory; one byte, on the thread the scripts run on.
    unsafe { std::ptr::write_volatile(target as *mut u8, byte) };
    match image.read::<WINDOW>(at).map(|bytes| state(&bytes)) {
        Some(now) if now == want => Applied::Changed(want),
        Some(_) | None => Applied::Unexpected(image.read::<WINDOW>(at).unwrap_or([0; WINDOW])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nine bytes as the program file of the supported build has them.
    const FILE: [u8; WINDOW] = [0xDD, 0x0B, 0xD9, 0xE4, 0x20, 0xA6, 0xAA, 0x50, 0x62];

    #[test]
    fn the_window_matches_the_program() {
        assert_eq!(GAME, FILE);
        // Read back as instructions: push_0, cgt_i32, brz_short 3 (past the return), return.
        let ops = [
            [FILE[0], FILE[1]],
            [FILE[2], FILE[3]],
            [FILE[4], FILE[5]],
            [FILE[7], FILE[8]],
        ];
        assert_eq!(ops.map(decode_opcode), [PUSH_0, CGT_I32, BRZ_SHORT, RETURN]);
        assert_eq!(decode_operand(FILE[OPERAND_AT], 0), GAME_REL);
    }

    #[test]
    fn removed_branches_onto_the_return_and_only_its_operand_changes() {
        assert_eq!(decode_operand(REMOVED[OPERAND_AT], 0), REMOVED_REL);
        let differ: Vec<usize> = (0..WINDOW).filter(|&i| GAME[i] != REMOVED[i]).collect();
        assert_eq!(differ, [OPERAND_AT]);
        // A short branch lands `rel` bytes after its opcode: the game's past the `return` (two
        // bytes), ours on it.
        let operand = WINDOW_START + u32::try_from(OPERAND_AT).unwrap();
        let return_at = operand + 1;
        assert_eq!(operand + u32::from(REMOVED_REL), return_at);
        assert_eq!(operand + u32::from(GAME_REL), return_at + 2);
    }

    #[test]
    fn changes_only_from_a_known_state_and_both_ways() {
        assert_eq!(state(&GAME), Patch::Game);
        assert_eq!(state(&REMOVED), Patch::Removed);
        assert_eq!(change(&GAME, Patch::Removed), Some(REMOVED[OPERAND_AT]));
        assert_eq!(change(&REMOVED, Patch::Game), Some(GAME[OPERAND_AT]));
        // Already there: nothing to write (applying twice is the same as once).
        assert_eq!(change(&GAME, Patch::Game), None);
        assert_eq!(change(&REMOVED, Patch::Removed), None);
        // Anything else is left alone.
        let mut other = GAME;
        other[0] ^= 1;
        assert_eq!(state(&other), Patch::Unknown);
        assert_eq!(change(&other, Patch::Removed), None);
        let mut other = GAME;
        other[OPERAND_AT] = encode_operand(2, 0);
        assert_eq!(change(&other, Patch::Game), None);
        assert_eq!(change(&GAME, Patch::Unknown), None);
    }

    #[test]
    fn the_window_is_inside_the_library() {
        assert!(WINDOW_START + WINDOW as u32 <= LIBRARY.code_length);
    }
}

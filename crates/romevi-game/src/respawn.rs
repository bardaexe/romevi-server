// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own respawn after a death, held back: only the server brings a player back.
//!
//! The scripts' shared library ([`LIBRARY`]) runs the player's life as a state machine, for
//! `story000` in free roam, which stays alive online for the pause menu and the map:
//!
//! - **playing**, until the player is dead or arrested, then **dead** (update at `0x7F8F21`), which
//!   shows the game's death screen, an object of its own with states of its own;
//! - the death screen shows for 3.5 seconds, fades the screen to black and reports that it is over;
//!   dead then goes on to the game's respawn: a place looked for, the player resurrected and moved
//!   there, a short scene, the fade in;
//! - when the player is alive again while it is still **dead**, it fades out and goes straight to its
//!   last state, which gives back the controls, the clock, the fade and the screen's effects, moves
//!   nobody, and is **playing** again.
//!
//! The server's spawn is that last way, but at its 8 seconds the game's respawn was already under way
//! and moved the player again. The library has no switch for it: the one flag that makes it wait is a
//! mission's and counts 30 seconds at most. So its code is changed at [`SITES`] ([`hold`]):
//!
//! 1. dead never goes on to the respawn: each of its four ways there leads to the way that stays dead;
//! 2. the death screen never fades to black by itself: it shows until the player is alive;
//! 3. alive again, dead goes to its last state without a fade.
//!
//! All of it is read in the script's code; that the sites do this in the running game needs a death on
//! a server. As in [`crate::map`], nothing is written unless every check passes: the library's hash and
//! code length, and the bytes of **every** site being exactly the game's or exactly ours, in memory that
//! may be written. It is never put back: the way from a server to single player starts the game anew, and
//! single player changes nothing.

use crate::image::Image;
use crate::script::program::{Library, Missing, encode_opcode, encode_operand};

/// The library nearly every script imports, the player's life among much else.
pub const LIBRARY: Library = Library {
    hash: 0x08D1_7348,
    code_length: 0x9D_2547,
};

/// The bytes checked at each site.
pub const WINDOW: usize = 6;

/// The VM's jumps: a `s32` and a `s8` operand, counted from the operand.
const JUMP: u16 = 156;
const JUMP_SHORT: u16 = 157;
/// An opcode's bytes.
const OPCODE: usize = 2;

/// One place in the library's code (offsets in it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub at: u32,
    /// The bytes there as the library has them.
    game: [u8; WINDOW],
    /// Where a jump written there leads.
    to: u32,
    jump: Jump,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Jump {
    /// The first three bytes.
    Short,
    /// All six.
    Long,
}

/// Dead, returning "nothing yet".
const STAYS_DEAD: u32 = 0x7F_9480;
/// Dead, returning "alive again", past the fade out before it.
const ALIVE_AGAIN: u32 = 0x7F_90BF;
/// The death screen's state while it shows, returning "nothing yet".
const STILL_SHOWS: u32 = 0x5B_D4B2;

/// Dead: `push_param_0`, `offset_o8_w 1056`, the start of the way to a respawn that waits for what the
/// player carried.
const WAY_WITH_CARRIED: [u8; WINDOW] = [0x7A, 0x08, 0xB2, 0xC9, 0x25, 0x00];

/// What is changed, in the code's order.
pub const SITES: [Site; 7] = [
    // The death screen after its 3.5 seconds: `load_i32_p0_o8 76`, `tee_local`, which begin the fade to
    // black. One for a screen the player ends by a key, one for the plain screen.
    Site {
        at: 0x5B_D16F,
        game: [0x89, 0x82, 0x79, 0xA0, 0x87, 0xFD],
        to: STILL_SHOWS,
        jump: Jump::Long,
    },
    Site {
        at: 0x5B_D377,
        game: [0x89, 0x82, 0x79, 0xA0, 0x87, 0x75],
        to: STILL_SHOWS,
        jump: Jump::Long,
    },
    // Alive again: `push_0`, `push_0`, the start of the fade out.
    Site {
        at: 0x7F_904C,
        game: [0xDD, 0x0B, 0xDD, 0x0B, 0x3E, 0x5D],
        to: ALIVE_AGAIN,
        jump: Jump::Short,
    },
    // The death screen is over, then the same once it was skipped: with something carried, and without
    // (`push_8`, `return_1`).
    Site {
        at: 0x7F_9430,
        game: WAY_WITH_CARRIED,
        to: STAYS_DEAD,
        jump: Jump::Short,
    },
    Site {
        at: 0x7F_9448,
        game: [0xC5, 0x2D, 0x8D, 0xE6, 0x03, 0x8B],
        to: STAYS_DEAD,
        jump: Jump::Short,
    },
    Site {
        at: 0x7F_9464,
        game: WAY_WITH_CARRIED,
        to: STAYS_DEAD,
        jump: Jump::Short,
    },
    Site {
        at: 0x7F_947C,
        game: [0xC5, 0x2D, 0x8D, 0xE6, 0xB9, 0x3E],
        to: STAYS_DEAD,
        jump: Jump::Short,
    },
];

impl Site {
    /// The bytes there with our jump over the game's.
    fn held(&self) -> [u8; WINDOW] {
        let mut bytes = self.game;
        let far = i64::from(self.to) - i64::from(self.at) - OPCODE as i64;
        let (opcode, operand) = match self.jump {
            Jump::Short => (JUMP_SHORT, vec![far as u8]),
            Jump::Long => (JUMP, (far as i32).to_le_bytes().to_vec()),
        };
        bytes[..OPCODE].copy_from_slice(&encode_opcode(opcode));
        for (index, value) in operand.into_iter().enumerate() {
            bytes[OPCODE + index] = encode_operand(value, index);
        }
        bytes
    }
}

/// What [`hold`] found or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// The game's own respawn was held already.
    Already,
    /// It is held from now on.
    Changed,
    /// The library is not there now (not loaded yet).
    Missing(Missing),
    /// The bytes at this code offset are neither the game's nor ours: nothing written.
    Unexpected(u32, [u8; WINDOW]),
    /// The memory cannot be written: nothing written.
    ReadOnly,
}

/// Which of [`SITES`] have to change, by what they hold (`read` gives a site's bytes): none of them may
/// be anything but the game's or ours.
fn changes(read: impl Fn(&Site) -> Option<[u8; WINDOW]>) -> Result<Vec<&'static Site>, Applied> {
    let mut found = Vec::new();
    for site in &SITES {
        let bytes = read(site).ok_or(Applied::Missing(Missing::Program))?;
        if bytes == site.game {
            found.push(site);
        } else if bytes != site.held() {
            return Err(Applied::Unexpected(site.at, bytes));
        }
    }
    Ok(found)
}

/// Hold the game's own respawn after a death, if every check passes.
///
/// # Safety
/// On the game's main thread, where the game's scripts run, so no script is inside the functions
/// while their bytes change.
pub unsafe fn hold(image: &Image) -> Applied {
    let code = match LIBRARY.code(image) {
        Ok(code) => code,
        Err(missing) => return Applied::Missing(missing),
    };
    let read = |site: &Site| image.read::<WINDOW>(code + u64::from(site.at));
    let sites = match changes(read) {
        Ok(sites) if sites.is_empty() => return Applied::Already,
        Ok(sites) => sites,
        Err(applied) => return applied,
    };
    let last = WINDOW as u64 - 1;
    let writable = |site: &&Site| {
        let at = code + u64::from(site.at);
        crate::memory::writable(at) && crate::memory::writable(at + last)
    };
    if !sites.iter().all(writable) {
        return Applied::ReadOnly;
    }
    for site in sites {
        let at = code + u64::from(site.at);
        for (index, byte) in site.held().into_iter().enumerate() {
            // SAFETY: the address was just read as this site's of the program the store holds, in
            // committed writable memory, on the thread the scripts run on.
            unsafe { std::ptr::write_volatile((at + index as u64) as *mut u8, byte) };
        }
    }
    match changes(read) {
        Ok(left) if left.is_empty() => Applied::Changed,
        Ok(left) => Applied::Unexpected(left[0].at, left[0].game),
        Err(applied) => applied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::program::{decode_opcode, decode_operand};

    /// Where the instruction in `bytes` at code offset `at` jumps to, read as the VM does.
    fn target(at: u32, bytes: &[u8; WINDOW]) -> i64 {
        let operand = |index: usize| decode_operand(bytes[OPCODE + index], index);
        let far = match decode_opcode([bytes[0], bytes[1]]) {
            JUMP_SHORT => i64::from(operand(0) as i8),
            JUMP => i64::from(i32::from_le_bytes([
                operand(0),
                operand(1),
                operand(2),
                operand(3),
            ])),
            other => panic!("{other} is no jump"),
        };
        i64::from(at) + OPCODE as i64 + far
    }

    #[test]
    fn a_jump_is_encoded_as_the_library_s_own_are() {
        // Two of its own: `jump` at 0x5BD114 to the way that still shows, `jump_short` at 0x5BCFC7.
        const OWN_LONG: [u8; WINDOW] = [0x2C, 0x95, 0x09, 0xBB, 0xA7, 0xB6];
        const OWN_SHORT: [u8; 3] = [0x69, 0x19, 0x9A];
        let long = Site {
            at: 0x5B_D114,
            game: [0; WINDOW],
            to: STILL_SHOWS,
            jump: Jump::Long,
        };
        assert_eq!(long.held(), OWN_LONG);
        assert_eq!(target(long.at, &OWN_LONG), i64::from(STILL_SHOWS));
        let short = Site {
            at: 0x5B_CFC7,
            game: [0; WINDOW],
            to: 0x5B_CFFC,
            jump: Jump::Short,
        };
        assert_eq!(short.held()[..3], OWN_SHORT);
    }

    #[test]
    fn every_site_leads_where_it_says_and_a_short_jump_reaches() {
        for site in &SITES {
            let held = site.held();
            assert_eq!(target(site.at, &held), i64::from(site.to), "{:#X}", site.at);
            assert_ne!(held, site.game);
            if site.jump == Jump::Short {
                assert_eq!(held[3..], site.game[3..], "the rest is never reached");
            }
            assert!(site.at + WINDOW as u32 <= LIBRARY.code_length);
        }
        assert!(SITES.windows(2).all(|two| two[0].at < two[1].at));
    }

    #[test]
    fn every_site_changes_once_and_a_half_done_change_is_finished() {
        assert_eq!(changes(|site| Some(site.game)).unwrap().len(), SITES.len());
        assert!(changes(|site| Some(site.held())).unwrap().is_empty());
        // The death screen's two are done, dead's five are not.
        let half = |site: &Site| {
            let done = site.to == STILL_SHOWS;
            Some(if done { site.held() } else { site.game })
        };
        assert_eq!(changes(half).unwrap().len(), SITES.len() - 2);
    }

    #[test]
    fn one_foreign_byte_anywhere_leaves_everything_alone() {
        for foreign in &SITES {
            for index in 0..WINDOW {
                let read = |site: &Site| {
                    let mut bytes = site.game;
                    if site.at == foreign.at {
                        bytes[index] ^= 0xFF;
                    }
                    Some(bytes)
                };
                let found = changes(read).unwrap_err();
                assert!(matches!(found, Applied::Unexpected(at, _) if at == foreign.at));
            }
        }
        let gone = changes(|_| None).unwrap_err();
        assert_eq!(gone, Applied::Missing(Missing::Program));
    }
}

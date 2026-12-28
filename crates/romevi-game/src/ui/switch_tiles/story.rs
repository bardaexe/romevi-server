// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The story's own hand on the switch, held back on a server.
//!
//! `story000` stays alive online for the pause menu and the map, and its character switch with it: every
//! frame it fills the tiles with the story's two people or takes them down. Two functions of its library
//! do that: the switch's frame, and the one that fills the tiles, which others call too. Both give
//! nothing back, so each is made to return at once, behind its first instruction ([`SITES`]).
//!
//! As in [`crate::respawn`], nothing is written unless the library's hash and code length and the bytes of
//! both sites are exactly the game's or exactly ours, in memory that may be written; and it is never put
//! back: the way from a server to single player starts the game anew, and single player changes nothing.

use crate::image::Image;
use crate::map::LIBRARY;
use crate::script::program::{Missing, encode_opcode};

/// The bytes checked at each site.
pub const WINDOW: usize = 8;
/// The VM's `return` of a function that gives nothing back.
const RETURN: u16 = 144;
const OPCODE: usize = 2;

/// A place in the library's code, and the bytes there as the library has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Site {
    at: u32,
    game: [u8; WINDOW],
}

const SITES: [Site; 2] = [
    // The tiles filled: past `enter_w`, at `push_param_1`.
    Site {
        at: 0x9_5A0F,
        game: [0xB7, 0x8C, 0xD7, 0x32, 0x5E, 0xB3, 0xA2, 0xDB],
    },
    // The switch's frame: past `enter_w`, at `load_u64_p0_o8`.
    Site {
        at: 0x25_8156,
        game: [0x03, 0x8B, 0x75, 0x3E, 0x5D, 0x85, 0x03, 0x8B],
    },
];

impl Site {
    fn held(&self) -> [u8; WINDOW] {
        let mut bytes = self.game;
        bytes[..OPCODE].copy_from_slice(&encode_opcode(RETURN));
        bytes
    }
}

/// What [`hold`] found or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    Already,
    Changed,
    /// The library is not there now (not loaded yet).
    Missing(Missing),
    /// The bytes at this code offset are neither the game's nor ours: nothing written.
    Unexpected(u32, [u8; WINDOW]),
    /// The memory cannot be written: nothing written.
    ReadOnly,
}

impl Held {
    /// The story leaves the tiles alone.
    pub fn is_held(self) -> bool {
        matches!(self, Self::Already | Self::Changed)
    }
}

/// Which of [`SITES`] have to change (`read` gives a site's bytes).
fn changes(read: impl Fn(&Site) -> Option<[u8; WINDOW]>) -> Result<Vec<&'static Site>, Held> {
    let mut found = Vec::new();
    for site in &SITES {
        let bytes = read(site).ok_or(Held::Missing(Missing::Program))?;
        if bytes == site.game {
            found.push(site);
        } else if bytes != site.held() {
            return Err(Held::Unexpected(site.at, bytes));
        }
    }
    Ok(found)
}

/// Hold the story's switch back, if every check passes.
///
/// # Safety
/// On the game's main thread, where the game's scripts run, so no script is inside the functions while
/// their bytes change; never in single player.
pub unsafe fn hold(image: &Image) -> Held {
    let code = match LIBRARY.code(image) {
        Ok(code) => code,
        Err(missing) => return Held::Missing(missing),
    };
    let read = |site: &Site| image.read::<WINDOW>(code + u64::from(site.at));
    let sites = match changes(read) {
        Ok(sites) if sites.is_empty() => return Held::Already,
        Ok(sites) => sites,
        Err(held) => return held,
    };
    let writable = |site: &&Site| {
        let at = code + u64::from(site.at);
        crate::memory::writable(at) && crate::memory::writable(at + OPCODE as u64 - 1)
    };
    if !sites.iter().all(writable) {
        return Held::ReadOnly;
    }
    for site in sites {
        let at = code + u64::from(site.at);
        for (index, byte) in encode_opcode(RETURN).into_iter().enumerate() {
            // SAFETY: the address was just read as this site's of the program the store holds, in
            // committed writable memory, on the thread the scripts run on.
            unsafe { std::ptr::write_volatile((at + index as u64) as *mut u8, byte) };
        }
    }
    match changes(read) {
        Ok(left) if left.is_empty() => Held::Changed,
        Ok(left) => Held::Unexpected(left[0].at, left[0].game),
        Err(held) => held,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_function_returns_as_it_does_itself_and_nothing_else_changes() {
        // The library's own `return`, as both functions end.
        const OWN: [u8; OPCODE] = [0x50, 0x62];
        for site in &SITES {
            assert_eq!(site.held()[..OPCODE], OWN);
            assert_eq!(site.held()[OPCODE..], site.game[OPCODE..]);
            assert!(site.at + WINDOW as u32 <= LIBRARY.code_length);
        }
    }

    #[test]
    fn unknown_bytes_at_one_site_leave_both_alone() {
        assert_eq!(
            changes(|site| Some(site.game)).map(|sites| sites.len()),
            Ok(2)
        );
        assert_eq!(changes(|site| Some(site.held())), Ok(Vec::new()));
        let foreign = |site: &Site| {
            let own = site.at == SITES[0].at;
            Some(if own { site.game } else { [0xAB; WINDOW] })
        };
        let left = Held::Unexpected(SITES[1].at, [0xAB; WINDOW]);
        assert_eq!(changes(foreign), Err(left));
    }
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 1535, commit
// cccd15af: `mods/sixm/src/map_visibility.rs` (the reader of a page's state). Changed by the
// ROME VI contributors, 2026: the registry is searched by halves in memory behind a trait, and
// its size is bounded.

//! The game's screens and UI apps: the manager keeps a table of them sorted by hash, and each
//! says whether it is on screen.

use super::code::SCREEN_MANAGER;
use super::memory::Memory;
use crate::image::Image;

/// The pause menu's app: `pause_menu`.
pub const PAUSE_MENU: u32 = 0x01C4_6AD2;
/// The Settings screen's app: `settings_menu`.
pub const SETTINGS: u32 = 0x7241_7E17;
/// The pages the pause menu opens, each an app of its own: `map`, `progress`, `help_menu`, and one
/// whose name is not known. While one is up, the pause menu's own app is not on screen.
pub const PAGES: [u32; 5] = [0x8646_B488, 0x40F5_7733, 0xD18A_333E, 0xB166_58E1, SETTINGS];

/// The manager's table of apps, and how many it holds (16 bits).
const TABLE: u64 = 0x20;
const COUNT: u64 = 0x28;
/// A row of the table: the app's hash, then a pointer to it.
const ROW_BYTES: u64 = 16;
const ROW_APP: u64 = 8;
/// The most apps a table is believed to hold: this build has 29.
const MOST_APPS: u16 = 256;
/// An app's phase, one byte.
const PHASE: u64 = 0x3A;

/// An app that is not on screen (in a memory dump taken in play, every app but the HUD's).
pub const PHASE_IDLE: u8 = 1;
/// An app that is on screen.
pub const PHASE_SHOWN: u8 = 2;

/// One of the game's apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct App {
    pub at: u64,
    pub phase: u8,
}

/// The manager of the game's screens, once the game has made it.
pub fn manager(image: &Image) -> Option<u64> {
    image.pointer(image.at(SCREEN_MANAGER))
}

/// The app `hash` in the table of the manager at `manager`.
pub fn find(memory: &impl Memory, manager: u64, hash: u32) -> Option<App> {
    let table = memory.pointer(manager + TABLE)?;
    let count = memory
        .u16(manager + COUNT)
        .filter(|&count| count <= MOST_APPS)?;
    let (mut low, mut high) = (0, u64::from(count));
    while low < high {
        let middle = (low + high) / 2;
        let row = table + middle * ROW_BYTES;
        match memory.u32(row)?.cmp(&hash) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => {
                let at = memory.pointer(row + ROW_APP)?;
                let phase = memory.u8(at + PHASE)?;
                return Some(App { at, phase });
            }
        }
    }
    None
}

/// The phase of the app `hash` now.
pub fn phase(image: &Image, hash: u32) -> Option<u8> {
    find(image, manager(image)?, hash).map(|app| app.phase)
}

#[cfg(test)]
mod tests {
    use super::super::memory::Made;
    use super::*;

    const MANAGER: u64 = 0x10_0000;
    const ROWS: u64 = 0x20_0000;
    const APPS: u64 = 0x30_0000;

    fn registry(hashes: &[u32]) -> Made {
        let mut memory = Made::default();
        memory.put_u64(MANAGER + TABLE, ROWS);
        memory.put_u16(MANAGER + COUNT, hashes.len() as u16);
        for (index, hash) in hashes.iter().enumerate() {
            let index = index as u64;
            let app = APPS + index * 0x100;
            memory.put_u32(ROWS + index * ROW_BYTES, *hash);
            memory.put_u64(ROWS + index * ROW_BYTES + ROW_APP, app);
            memory.put(app + PHASE, &[index as u8]);
        }
        memory
    }

    #[test]
    fn every_app_is_found_by_its_hash_and_no_other() {
        let hashes = [PAUSE_MENU, 0x1000_0000, SETTINGS, 0x9000_0000, 0xFFFF_FFFE];
        let memory = registry(&hashes);
        for (index, hash) in hashes.iter().enumerate() {
            let app = find(&memory, MANAGER, *hash).unwrap();
            assert_eq!(app.phase, index as u8);
            assert_eq!(app.at, APPS + index as u64 * 0x100);
            assert_eq!(find(&memory, MANAGER, hash.wrapping_add(1)), None);
        }
        assert_eq!(find(&registry(&[]), MANAGER, SETTINGS), None);
    }

    #[test]
    fn a_table_that_cannot_be_one_is_not_read() {
        let mut memory = registry(&[SETTINGS]);
        memory.put_u16(MANAGER + COUNT, MOST_APPS + 1);
        assert_eq!(find(&memory, MANAGER, SETTINGS), None, "too many");
        memory.put_u16(MANAGER + COUNT, 3);
        assert_eq!(find(&memory, MANAGER, 0xF000_0000), None, "rows missing");
        assert_eq!(find(&memory, MANAGER + 8, SETTINGS), None);
    }
}

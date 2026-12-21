// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the game's texture stores and alias tables are, and the functions that load them. Read
//! from this build's own code (the loader `0x3BDD340`, the alias loader `0x1ACD830`, the
//! truncation `0x3BDD9F0`, the lookups `0x3BDCF50` and `0x4F66960`, the mark `0x586E5A0`, and
//! the game's own callers of them, `0x1ACD760`, `0x1ACD7A0`, `0x582C370` and `0x3E43900`); the
//! design notes (`docs/design/GAME-TEXTURES.md`) explain them. The byte patterns are the
//! functions' first bytes in this build: nothing is called before its bytes matched
//! ([`supported`]).

use crate::image::Image;
use crate::ui::code::{Code, all_hold};

/// The number of stores loaded (`u32`). The loader traps at 255.
pub const STORE_COUNT: u64 = 0x0929_CF18;
/// The stores' records, 255 pointers.
pub const STORES: u64 = 0x0929_CF20;
/// The number of alias tables loaded (`u32`). The alias loader traps at 255.
pub const ALIAS_COUNT: u64 = 0x0929_FF20;
/// The alias tables' records, 255 pointers.
pub const ALIAS_TABLES: u64 = 0x0929_D720;
/// Set when the lookup index is built, cleared by every load (`u8`).
pub const INDEX_BUILT: u64 = 0x0929_DF18;
/// The game's mark (`u32`, alias tables above 16 bits, stores below) and whether it was taken
/// (`u8`): what the game's session content keeps when it ends.
pub const GAME_MARK: u64 = 0x098C_C2A0;
pub const GAME_MARK_TAKEN: u64 = 0x098C_C2A4;
/// The mutex every store and alias load and unload of the game takes (the "mount mutex").
pub const MOUNT_MUTEX: u64 = 0x098C_C238;
/// The game's graphics are up when this is not zero: the game's own store load tests it.
pub const GRAPHICS_READY: u64 = 0x09C3_E060;
/// The device a store is opened with (a pointer), set by the game's own store load to the
/// device of the path it loads.
pub const STORE_DEVICE: u64 = 0x09C3_E068;
/// The `g:` device (a static object) and its vtable: the only device whose files the mip reads
/// take.
pub const G_DEVICE: u64 = 0x078F_5E80;
pub const G_DEVICE_VTABLE: u64 = 0x062F_C550;
/// The number of texture classes (`u32`): 4096 at most (12 bits of a texture's record).
pub const CLASS_COUNT: u64 = 0x092A_7F30;

/// Bytes into a store's record: its count of textures (`u32`) and the JOAAT of the path it was
/// loaded by (`u32`).
pub const STORE_RECORD_COUNT: u64 = 0x20;
pub const STORE_RECORD_PATH_HASH: u64 = 0x24;

/// `bool load_store_file(const char* path)`: the store loader proper. Waits for texture
/// streaming to be idle, opens the path with the device in [`STORE_DEVICE`], reads the store.
pub const LOAD_STORE: Code = Code {
    name: "the texture store loader",
    rva: 0x3BD_D340,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 88 02 00 00 48 89 CE 49 BF",
};
/// `void load_alias_file(const char* path)`: the alias table loader.
pub const LOAD_ALIAS: Code = Code {
    name: "the texture alias loader",
    rva: 0x1AC_D830,
    bytes: "41 57 41 56 41 54 56 57 53 48 83 EC 28 48 89 CE 49 BF 00 00 00 00 FF FF",
};
/// `void truncate(u32 mark)`: removes the stores and alias tables above a mark, then rebuilds
/// the lookup index.
pub const TRUNCATE: Code = Code {
    name: "the texture store truncation",
    rva: 0x3BD_D9F0,
    bytes: "41 57 41 56 41 54 56 57 55 53 48 83 EC 30 8B 1D ?? ?? ?? ?? 8B 3D",
};
/// `u64 resolve_alias(u64 key)`: the key the alias tables give a key (the key when none does).
pub const RESOLVE_ALIAS: Code = Code {
    name: "the texture alias lookup",
    rva: 0x3BD_CF50,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 28 65 48 8B 04 25 58 00 00",
};
/// `texinfo* find_locked(u64 key)`: the texture of a key, null when there is none.
pub const FIND: Code = Code {
    name: "the texture lookup",
    rva: 0x4F6_6960,
    bytes: "56 48 83 EC 20 65 48 8B 04 25 58 00 00 00 48 89 CE 48 8B 00 83 B8 20 0B",
};
/// `u32 current_mark()`: `(alias tables << 16) | stores`.
pub const CURRENT_MARK: Code = Code {
    name: "the texture stores' mark",
    rva: 0x586_E5A0,
    bytes: "8B 05 ?? ?? ?? ?? C1 E0 10 0B 05 ?? ?? ?? ?? C3",
};
/// `void lock(mutex*)`: the game's recursive mutex, as its own store loads take
/// [`MOUNT_MUTEX`].
pub const LOCK: Code = Code {
    name: "the game's mutex lock",
    rva: 0x4B40,
    bytes: "41 57 41 56 56 57 55 53 48 83 EC 28 8B 69 1C 48 8B 19 65 48 8B 04 25 58",
};
/// `void unlock(mutex*)`.
pub const UNLOCK: Code = Code {
    name: "the game's mutex unlock",
    rva: 0x4D9_DAB0,
    bytes: "48 8B 01 FF 49 10 75 2A 49 B8 00 00 00 00 FF FF FF FF 44 8D 48 FF 48 89",
};

/// Every function the steps call, for the one check before the first.
pub const ALL: [&Code; 8] = [
    &LOAD_STORE,
    &LOAD_ALIAS,
    &TRUNCATE,
    &RESOLVE_ALIAS,
    &FIND,
    &CURRENT_MARK,
    &LOCK,
    &UNLOCK,
];

/// Whether every function starts with its bytes in this game (each checked and logged once).
pub fn supported(image: &Image) -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| all_hold(image, &ALL))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::code::runs;

    #[test]
    fn every_pattern_reads() {
        for code in ALL {
            assert!(!runs(code.bytes).is_empty(), "{}", code.name);
        }
    }
}

// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors: RoxiiCz.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, pull request 132 (commit
// 8b98c837): `mods/sixm/src/game_font.rs` (`CREATE`, `VTABLE`, `OPEN_INDEX`, `CALLS`, `NAME`,
// `READ`, `CLOSE`, `SIZE`, `MOST_BYTES`, the file list's offsets). Changed by the ROME VI
// contributors, 2026: written as the UI's checked functions (`crate::ui::code::Code`), each call
// with the vtable slot that must hold it, a file of its own.

//! The title's functions the game's fonts are read with, the bytes each must start with, and the
//! archive object's layout. FasterMP has them from VISE's findings for this build
//! (`docs/ui/pictures.md`, `core/src/game_ui.cpp`): the factory that makes the game's archive
//! objects, the archive's own calls through its vtable, and opening a file by its place.

use crate::ui::code::Code;

/// The factory that makes (and opens) an archive object: `(source, out, ...)`, the new object
/// written to `*out`. Hooked: its first [`FACTORY_MOVED`] bytes (four pushes) move to the
/// trampoline.
pub const FACTORY: Code = Code {
    name: "the archive factory",
    rva: 0xFC_2490,
    bytes: "41 56 56 57 55 53 48 83 EC 30 48 89 D6 48 89 CB",
};
pub const FACTORY_MOVED: usize = 5;

/// An archive object's vtable: the object's first word.
pub const ARCHIVE_VTABLE: u64 = 0x62F_D480;

/// Opening a file of an archive by its place in the archive's list: `(archive, index) ->
/// handle`, 0 for none.
pub const OPEN_BY_INDEX: Code = Code {
    name: "the archive's open by index",
    rva: 0x15D_BD90,
    bytes: "56 57 48 83 EC 28 48 89 CF E8 42 00 00 00 48 85 C0",
};

/// A call of the archive through its vtable: the slot's offset, and the function it must hold.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    pub offset: u64,
    pub code: Code,
}

/// `(archive) -> name`: the archive's path, a C string.
pub const NAME: Slot = Slot {
    offset: 0x1F0,
    code: Code {
        name: "the archive's name",
        rva: 0x55B_2740,
        bytes: "48 8B 41 08 0F B6 50 47 48 8B 48 38",
    },
};
/// `(archive, handle, buffer, length) -> bytes read`.
pub const READ: Slot = Slot {
    offset: 0x50,
    code: Code {
        name: "the archive's read",
        rva: 0x31_4330,
        bytes: "41 56 56 57 55 53 48 83 EC 30 44 89 CE 4C 89 C7",
    },
};
/// `(archive, handle)`: the file let go.
pub const CLOSE: Slot = Slot {
    offset: 0x88,
    code: Code {
        name: "the archive's close",
        rva: 0x9D_F730,
        bytes: "48 83 EC 28 48 89 D1 E8",
    },
};
/// `(archive, handle) -> size`: the file's size in bytes.
pub const SIZE: Slot = Slot {
    offset: 0x98,
    code: Code {
        name: "the archive's file size",
        rva: 0x4_9180,
        bytes: "E9 0B 00 00 00",
    },
};
/// Every call through the vtable.
pub const SLOTS: [&Slot; 4] = [&NAME, &READ, &CLOSE, &SIZE];

/// An archive object's file list (a pointer), and the count of its files (a `u32` in the list).
pub const FILE_LIST: u64 = 0x30;
pub const FILE_COUNT: u64 = 0x24;
/// The most files a font archive is believed to hold.
pub const MOST_FILES: u32 = 4096;
/// The largest movie read: the font library is under 1 MiB.
pub const MOST_MOVIE_BYTES: i64 = 16 << 20;
/// The end of the font archive's path.
pub const FONT_ARCHIVE: &str = "scaleform_fontlib.rpf";

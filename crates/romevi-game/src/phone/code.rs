// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// Copyright (c) 2026 the FasterMP (formerly SixM) contributors: RoxiiCz.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Changed by the ROME VI contributors, 2026: `STORE_PUTS`, the picture store's functions a
// picture of the framework's own needs (for the screen text's pages, `put_picture`).

//! The title's functions the phone uses or hooks, and the bytes each must start with. Nothing is
//! hooked or called before every one of a group matched ([`APPS`], [`PICTURES`]).
//!
//! Offsets and bytes from FasterMP's `game_phone.rs`, `game_home.rs`, `game_text.rs` and
//! `game_picture.rs` (pull requests #325 and #343), which took them from VISE's findings for
//! this build.

use crate::image::Image;
use crate::ui::code::{self, Code};

/// A function whose entry is detoured: its first `moved` bytes (whole position-independent
/// instructions, at least 5) go to a trampoline; the rest of its pattern is only compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detour {
    pub code: Code,
    pub moved: usize,
}

impl Detour {
    /// The bytes that move: the pattern's first run, cut to `moved`.
    pub fn moved_bytes(&self) -> Vec<u8> {
        code::runs(self.code.bytes)
            .first()
            .filter(|(offset, run)| *offset == 0 && run.len() >= self.moved)
            .map(|(_, run)| run[..self.moved].to_vec())
            .unwrap_or_default()
    }
}

/// The stock apps of the home screen in free roam, by tile id, in the grid's order: WhatUp,
/// Scooter Bros, RydeMe, Contacts, Camera, BuckMe, Fitness, Gallery, Snapmatic, News, Weather,
/// Vice City Real Estate, WAiNK and Settings.
pub const STOCK_APPS: [u32; 14] = [
    0xDE4C_1007,
    0xBB08_193C,
    0xC703_DB5F,
    0xDAAF_4950,
    0x2558_4DB6,
    0x0C72_7881,
    0x0094_5AD8,
    super::GALLERY,
    0x590C_3B27,
    0x6EAF_6B7D,
    0x5E18_DE2B,
    0x6715_8214,
    0xC55F_9698,
    super::SETTINGS,
];

/// The UI event queue's peek, `u8 peek(u32 channel, record* out)`: the low byte of `rax` says
/// whether a record was copied out.
pub const PEEK: Code = Code {
    name: "the UI event queue's peek",
    rva: 0x44D_1130,
    bytes: "56 57 48 83 EC 28 48 85 D2 74 1D",
};
/// The call of [`PEEK`] in `EVENTS_UI_PEEK_MESSAGE`'s handler (+0x44CCBA0).
pub const PEEK_CALL: Code = Code {
    name: "EVENTS_UI_PEEK_MESSAGE's call of the peek",
    rva: 0x44C_CBC7,
    bytes: "E8 64 45 00 00",
};

/// The natives the phone's script hands its data to the UI with: an object registered by name,
/// one let go, a field changed, a list cleared, a text made.
pub const REGISTER: Detour = Detour {
    code: Code {
        name: "the UI's object register",
        rva: 0x44C_CEE0,
        bytes: "56 48 83 EC 30 83 79 10 00 48 89 CE 0F 88",
    },
    moved: 5,
};
pub const UNREGISTER: Detour = Detour {
    code: Code {
        name: "the UI's object unregister",
        rva: 0x44C_E460,
        bytes: "56 48 83 EC 30 83 79 10 00 48 89 CE 78 7F",
    },
    moved: 5,
};
pub const FIELD: Detour = Detour {
    code: Code {
        name: "the UI's field changed",
        rva: 0x44C_C9A0,
        bytes: "56 57 48 83 EC 28 83 79 10 00 48 89 CE 78 28",
    },
    moved: 6,
};
pub const CLEARED: Detour = Detour {
    code: Code {
        name: "the UI's list cleared",
        rva: 0x44C_C860,
        bytes: "56 57 48 83 EC 28 83 79 10 00 48 89 CE 78 28",
    },
    moved: 6,
};
pub const TEXT: Detour = Detour {
    code: Code {
        name: "the UI's text made",
        rva: 0x375_89B0,
        bytes: "56 57 53 48 83 EC 30 83 79 10 00 48 89 CE 78 44",
    },
    moved: 7,
};

/// The VM's functions that change a list: `new(out, class)`, the array store
/// `(array, index, value)` (with the collector's barrier), and the UI's notifies of a field
/// `(field)`, an append `(field)` and a removal `(field, index)`.
pub const NEW: Code = Code {
    name: "the VM's new",
    rva: 0x7C_D470,
    bytes: "56 57 53 48 83 EC 30 48 8D 5C 24 28 48 89 CE 48 89 D7",
};
pub const STORE: Code = Code {
    name: "the VM's array store",
    rva: 0x3DF_DBB0,
    bytes: "4C 8B 49 20 48 89 C8 45 8B 51 6C 41 F6 C2 1C 74 50",
};
pub const NOTIFY_FIELD: Code = Code {
    name: "the UI's field notify",
    rva: 0x151_7F10,
    bytes: "56 57 53 48 83 EC 30 48 89 CE E8",
};
/// The appended notify, also detoured for the Gallery (`gallery`).
pub const NOTIFY_APPENDED: Detour = Detour {
    code: Code {
        name: "the UI's appended notify",
        rva: 0x44D_1310,
        bytes: "56 57 53 48 83 EC 60 48 8D 54 24 20 48 C7 02 00 00 00 00 E8",
    },
    moved: 7,
};
pub const NOTIFY_REMOVED: Code = Code {
    name: "the UI's removed notify",
    rva: 0x5E5_26E0,
    bytes: "41 56 56 57 53 48 83 EC 68 89 D6 48 8D 54 24 28 48 C7 02 00 00 00 00",
};

/// The text lookup, detoured for labels of our own (`text`): its pattern is
/// [`crate::ui::FIND_ENTRY`]'s.
pub const FIND: Detour = Detour {
    code: crate::ui::FIND_ENTRY,
    moved: 16,
};

/// Every function the apps need.
pub const APPS: [&Code; 18] = [
    &PEEK,
    &PEEK_CALL,
    &REGISTER.code,
    &UNREGISTER.code,
    &FIELD.code,
    &CLEARED.code,
    &TEXT.code,
    &NEW,
    &STORE,
    &NOTIFY_FIELD,
    &NOTIFY_APPENDED.code,
    &NOTIFY_REMOVED,
    &crate::ui::LABEL_EXISTS,
    &crate::ui::FIND_ENTRY,
    &crate::ui::GET_WORDS,
    &crate::ui::LOCK,
    &crate::ui::UNLOCK,
    &FIND.code,
];

/// The picture store's functions: a texture made from pixels, a dictionary made and given it, the
/// dictionary registered under a key, whether a key is there, a texture let go, memory taken.
pub const CREATE_TEXTURE: Code = Code {
    name: "the renderer's texture create",
    rva: 0x34_BEB0,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 68",
};
pub const MAKE_DICTIONARY: Code = Code {
    name: "the picture dictionary's constructor",
    rva: 0x1D5_A370,
    bytes: "56 48 83 EC 20 48 89 CE E8",
};
pub const ADD_TEXTURE: Code = Code {
    name: "the picture dictionary's add",
    rva: 0x5C0_61F0,
    bytes: "56 57 53 48 83 EC 30 48 89 CF 89 54 24 24",
};
pub const REGISTER_DICTIONARY: Code = Code {
    name: "the picture store's register",
    rva: 0x1D5_A3E0,
    bytes: "41 57 41 56 56 57 55 53 48 83 EC 28 48 89 CF 48 8B 09",
};
pub const KEY_EXISTS: Code = Code {
    name: "the picture store's key test",
    rva: 0x1D5_A310,
    bytes: "44 8B 91 98 00 00 00 49 89 D0 48 89 D0 31 D2",
};
pub const RELEASE_TEXTURE: Code = Code {
    name: "the texture release",
    rva: 0x4FB_0380,
    bytes: "56 48 83 EC 20 66 B8 FF FF 66 F0 0F C1 41 46",
};
pub const ALLOCATE: Code = Code {
    name: "the aligned allocate",
    rva: 0x4F9_7130,
    bytes: "BA 10 00 00 00 E9",
};
/// The store's own lookup `(renderer, flags, key, texture hash, place)`, and its wrapper's call.
pub const STORE_LOOKUP: Code = Code {
    name: "the picture store's lookup",
    rva: 0x1A2_FED0,
    bytes: "41 56 56 57 55 53 48 83 EC 60",
};
pub const STORE_LOOKUP_WRAP: Code = Code {
    name: "the picture store lookup's wrapper call",
    rva: 0x1A2_FFF8,
    bytes: "E8 23 6F 60 02",
};
/// What the UI asks about a picture key, detoured to answer for ours: the asset lookup, the
/// ready test and the natural size.
pub const ASSET: Detour = Detour {
    code: Code {
        name: "the UI's picture asset lookup",
        rva: 0x403_7A10,
        bytes: "41 56 56 57 53 48 83 EC 58 48 89 CF 4C 89 C1",
    },
    moved: 9,
};
pub const READY_TEST: Detour = Detour {
    code: Code {
        name: "the UI's picture ready test",
        rva: 0x13B_8A20,
        bytes: "41 57 41 56 41 55 41 54 56 57 53 48 83 EC 30 4C 8B 79 08",
    },
    moved: 15,
};
pub const SIZE: Detour = Detour {
    code: Code {
        name: "the UI's picture size",
        rva: 0x15B_E960,
        bytes: "56 48 83 EC 20 48 C7 01 00 00 00 00 48 85 D2",
    },
    moved: 5,
};

/// The store's functions a picture of the framework's own needs, put in at once and drawn as a
/// sprite (`put_picture`): none of the UI's detours.
pub const STORE_PUTS: [&Code; 7] = [
    &CREATE_TEXTURE,
    &MAKE_DICTIONARY,
    &ADD_TEXTURE,
    &REGISTER_DICTIONARY,
    &KEY_EXISTS,
    &RELEASE_TEXTURE,
    &ALLOCATE,
];

/// Every function the pictures need.
pub const PICTURES: [&Code; 12] = [
    &CREATE_TEXTURE,
    &MAKE_DICTIONARY,
    &ADD_TEXTURE,
    &REGISTER_DICTIONARY,
    &KEY_EXISTS,
    &RELEASE_TEXTURE,
    &ALLOCATE,
    &STORE_LOOKUP,
    &STORE_LOOKUP_WRAP,
    &ASSET.code,
    &READY_TEST.code,
    &SIZE.code,
];

/// Every function of the title this module checks, for the check of the image file (the text
/// table's, shared with `ui`, are checked there).
pub const ALL: [&Code; 26] = [
    &PEEK,
    &PEEK_CALL,
    &REGISTER.code,
    &UNREGISTER.code,
    &FIELD.code,
    &CLEARED.code,
    &TEXT.code,
    &NEW,
    &STORE,
    &NOTIFY_FIELD,
    &NOTIFY_APPENDED.code,
    &NOTIFY_REMOVED,
    &CREATE_TEXTURE,
    &MAKE_DICTIONARY,
    &ADD_TEXTURE,
    &REGISTER_DICTIONARY,
    &KEY_EXISTS,
    &RELEASE_TEXTURE,
    &ALLOCATE,
    &STORE_LOOKUP,
    &STORE_LOOKUP_WRAP,
    &ASSET.code,
    &READY_TEST.code,
    &SIZE.code,
    &crate::ui::FIND_ENTRY,
    &crate::ui::LABEL_EXISTS,
];

/// Whether every one of `codes` holds in the running game.
pub fn all_hold(image: &Image, codes: &[&Code]) -> bool {
    code::all_hold(image, codes)
}

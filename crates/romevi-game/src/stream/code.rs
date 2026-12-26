// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the game's streaming functions are, and the bytes each starts with. The addresses,
//! the vtable slots, the module fields and the map-types recipe are VISE's (`vise-vfs`,
//! `src/plugins/vise-vfs/src/stream_hook.cpp`, github.com/letilav0/VISE, Copyright (c) 2026
//! letilav0, MIT; the root `NOTICE.md` holds the notice). The byte patterns were read from this
//! build's own image: nothing is called before its bytes matched ([`all_hold`]).

use crate::image::Image;
use crate::ui::code::{Code, all_hold};

/// `RawStreamer*`: the game's loose-file streamer (file collection 0). A pointer.
pub const RAW_STREAMER: u64 = 0x07BC_7FC0;
/// The raw streamer's vtable: what [`RAW_STREAMER`] must point at.
pub const RAW_VTABLE: u64 = 0x0631_CDD0;
/// The streaming manager (a pointer): zero until the game's streaming is up.
pub const STREAMING_MANAGER: u64 = 0x0764_B240;
/// The archetype (map types) store: the streaming module of [`MAP_TYPES_TYPE`].
pub const MAP_TYPES_STORE: u64 = 0x07C2_1AC8;
/// The file type of archetype files (`.ztyp`).
pub const MAP_TYPES_TYPE: u32 = 0x4A;
/// Where a store keeps how many slots it has (a u32): 7,500 for the archetype store in a dump of
/// this build, 6,308 of them in use, before `guards::type_files` gives it more.
pub const STORE_SLOT_COUNT: u64 = 0x44;
/// Where a store keeps the bitmap of its slots in use (a pointer): as [`MODULE_SLOT`] reads it
/// (`mov rdx, [rcx+60h]`, then the slot's bit at `slot >> 3`).
pub const STORE_USED_BITMAP: u64 = 0x60;

/// The file handle of every streaming index (a pointer to `u32`s, one an index): where the game
/// reads an asset from. [`SET_HANDLE`] writes it (`mov [table + index * 4], handle`).
pub const HANDLES: u64 = 0x0ABC_C598;
/// Whether each streaming index's file is a resource (a pointer to `u32`s, one bit an index).
/// [`SET_RESOURCE`] writes it.
pub const RESOURCE_BITS: u64 = 0x0ABC_C5B0;

/// Byte offsets of the raw streamer's vtable slots used.
pub const SLOT_ENTRY: u64 = 0x2A8;
pub const SLOT_HASH32: u64 = 0x2B0;
pub const SLOT_HASH64: u64 = 0x2B8;
pub const SLOT_TYPE: u64 = 0x2C0;
pub const SLOT_RESOURCE: u64 = 0x308;

/// `u16 entry(streamer, utf8 path)`: the loose file's entry index (`0xFFFF` refused).
pub const ENTRY: Code = Code {
    name: "the raw streamer's entry index",
    rva: 0x13D_EF20,
    bytes: "45 31 C0 41 B9 FF 00 00 00 E9 02 00 00 00",
};
/// `u32 hash32(streamer, handle)`: JOAAT of the lowercase stem.
pub const HASH32: Code = Code {
    name: "the raw streamer's 32-bit name",
    rva: 0x9E_D480,
    bytes: "56 48 81 EC 30 01 00 00 48 8D 74 24 30 41 B9 00 01 00 00 C7 44 24 20 00",
};
/// `u64 hash64(streamer, handle)`: Murmur64 of the lowercase stem.
pub const HASH64: Code = Code {
    name: "the raw streamer's 64-bit name",
    rva: 0x1FB_F160,
    bytes: "56 48 81 EC 30 01 00 00 48 8D 74 24 30 41 B9 00 01 00 00 C7 44 24 20 00",
};
/// `u32 file_type(streamer, handle)`: 0..254, `0xFF` unknown.
pub const FILE_TYPE: Code = Code {
    name: "the raw streamer's file type",
    rva: 0x2A8_9930,
    bytes: "56 48 81 EC 30 01 00 00 B8 0A 06 00 00 41 89 D0 C4 E2 78 F7 C2 41 81 E0",
};
/// `u8 is_resource(streamer, handle)`.
pub const IS_RESOURCE: Code = Code {
    name: "the raw streamer's resource flag",
    rva: 0xF_63B0,
    bytes: "B8 0A 06 00 00 C4 E2 78 F7 C2 81 E2 FF 03 00 00 48 8B 84 C1 A8 25 00 00",
};
/// `module* module(type_id)`: the streaming module of a file type.
pub const MODULE: Code = Code {
    name: "the streaming module of a file type",
    rva: 0x55A_EC90,
    bytes: "81 F9 FF 00 00 00 74 0F 48 63 C1 48 8D 15 ?? ?? ?? ?? 48 8B 04 C2 C3 31 C0 C3",
};
/// `u32* make(base_index, u32* out, local)`: a module's slot as a streaming index.
pub const MAKE_INDEX: Code = Code {
    name: "a streaming index from a module slot",
    rva: 0x4D9_EDB0,
    bytes: "41 81 E0 FF FF 3F 00 41 81 F8 FF FF 3F 00 74 0E 41 01 C8 48 89 D1 44 89 C2 E9",
};
/// `u8 loaded(streaming index)`.
pub const IS_LOADED: Code = Code {
    name: "whether a streaming index is loaded",
    rva: 0x4E5_1F40,
    bytes: "56 48 83 EC 20 89 CE E8 ?? ?? ?? ?? 81 E6 FF FF FF 0F 81 FE FF FF FF 0F 74 45",
};
/// `void set_handle(u32* streaming index, handle)`: the late replacement (route 3).
pub const SET_HANDLE: Code = Code {
    name: "pointing a streaming index at a file",
    rva: 0x556_1790,
    bytes: "56 57 48 83 EC 28 48 89 CF 8B 09 89 D6 E8 ?? ?? ?? ?? 84 C0 75 25 B8 FF FF FF 0F",
};
/// `void set_resource(streaming index, u8)`.
pub const SET_RESOURCE: Code = Code {
    name: "a streaming index's resource flag",
    rva: 0x55A_EC40,
    bytes: "81 E1 FF FF FF 0F B8 FF FF FF FF 81 F9 FF FF FF 0F 0F 45 C1 B9 01 00 00 00",
};
/// `u32* register(u32* out, handle)`: adds a file to its module (route 2). Traps when called
/// for a slot that exists and is loaded: it is only called after a [`MODULE`] lookup missed.
pub const REGISTER: Code = Code {
    name: "registering a streaming file",
    rva: 0x258_E220,
    bytes: "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 48 49 89 CE 48 8B 0D ?? ?? ?? ?? 89 D6",
};
/// `u8* slot(module, store index)`: a store's slot record.
pub const MODULE_SLOT: Code = Code {
    name: "a store's slot record",
    rva: 0x4DA_24A0,
    bytes: "89 D0 25 FF FF 3F 00 3D FF FF 3F 00 74 26 48 8B 51 60 41 89 C0 41 C1 E8 03",
};
/// `void request(lookup*, const u32* store index, const u32* streaming index, const u16*
/// flags)`: the permanent request that loads a registered archetype file.
pub const REQUEST_MAP_TYPES: Code = Code {
    name: "the permanent archetype request",
    rva: 0x1A2_4810,
    bytes: "41 56 56 57 53 48 83 EC 28 49 89 CE 48 89 D3 4C 89 C6 48 8D 0D ?? ?? ?? ?? 4C 89 CF 4C 89 F2 49 89 D8 E8",
};

/// Every function the routes call, for the one check before the first.
pub const ALL: [&Code; 13] = [
    &ENTRY,
    &HASH32,
    &HASH64,
    &FILE_TYPE,
    &IS_RESOURCE,
    &MODULE,
    &MAKE_INDEX,
    &IS_LOADED,
    &SET_HANDLE,
    &SET_RESOURCE,
    &REGISTER,
    &MODULE_SLOT,
    &REQUEST_MAP_TYPES,
];

/// The raw streamer's vtable slots and the function each must name.
pub const SLOTS: [(u64, &Code); 5] = [
    (SLOT_ENTRY, &ENTRY),
    (SLOT_HASH32, &HASH32),
    (SLOT_HASH64, &HASH64),
    (SLOT_TYPE, &FILE_TYPE),
    (SLOT_RESOURCE, &IS_RESOURCE),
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
    fn every_pattern_reads_and_every_slot_names_a_listed_function() {
        for code in ALL {
            assert!(!runs(code.bytes).is_empty(), "{}", code.name);
        }
        for (_, code) in SLOTS {
            assert!(ALL.iter().any(|listed| listed.rva == code.rva));
        }
    }
}

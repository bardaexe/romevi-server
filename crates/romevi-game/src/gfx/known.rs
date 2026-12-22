// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the Scaleform player of the supported build is made of, as this module relies on it: its
//! functions (with their first bytes), its data, and the class slots it calls through, each with
//! the function the slot must hold. Read from the supported build and a memory dump of it
//! (`docs/design/GFX.md`).

use crate::ui::code::Code;

/// The game's movie loader: `fn(loader, flags, path: *const c_char) -> definition` (it ORs in
/// "wait for completion" and "quiet open", 0x80001, and returns a new reference, or null). The
/// store's own load (`+0x4033BD0`) calls it with a `memory:$<address>,<length>,0:<tag>` path.
pub const LOAD: Code = Code {
    name: "the Scaleform movie loader",
    rva: 0x5A9_9D30,
    bytes: "4D 85 C0 74 1D 41 80 38 00",
};
/// Adds a drawable to the game's list of movies to draw: `fn(drawable, screen: u8)`, under the
/// list's own lock. It computes the drawable's draw key ([`draw::KEY`]) and sorts the list by
/// order. Screen drawables come through its thunk `+0x572A830` with `screen` 1.
pub const REGISTER: Code = Code {
    name: "the movie draw list's add",
    rva: 0x102_D7C0,
    bytes: "41 56 56 57 53 48 83 EC 38",
};
/// Takes a drawable out of the list: `fn(drawable)`, under the list's lock.
pub const UNREGISTER: Code = Code {
    name: "the movie draw list's remove",
    rva: 0x102_D8E0,
    bytes: "56 57 48 83 EC 28 48 89 CE",
};
/// The game drawable's command builder (its class slot [`draw::SLOT_BUILD`]): builds the draw
/// command of the movie and capture its holder names into the frame's command buffer. Ours uses
/// the game's.
pub const BUILD: Code = Code {
    name: "the movie draw command builder",
    rva: 0x542_F330,
    bytes: "56 57 48 83 EC 28 48 8B 41 78",
};
/// The game drawable's command size (slot [`draw::SLOT_SIZE`]): `mov eax, 0x30; ret`. The list's
/// gathering skips the call when the slot holds this function.
pub const COMMAND_SIZE: Code = Code {
    name: "the movie draw command size",
    rva: 0x55A_AD00,
    bytes: "B8 30 00 00 00 C3",
};
/// The calling thread's id as the player knows threads: what the game's movie lock gives the
/// movie as its capture thread.
pub const THREAD_ID: Code = Code {
    name: "the player's thread id",
    rva: 0x4E7_3670,
    bytes: "56 48 83 EC 20 65 48 8B 04",
};
/// A movie instance's release (`lock dec [movie+8]`, the delete at zero).
pub const MOVIE_RELEASE: Code = Code {
    name: "a movie instance's release",
    rva: 0x525_FC10,
    bytes: "56 57 48 83 EC 28 F0 FF 49 08",
};
/// A movie definition's release (what the store's entry assign does to the old one).
pub const DEFINITION_RELEASE: Code = Code {
    name: "a movie definition's release",
    rva: 0xD0_7710,
    bytes: "56 48 83 EC 20 F0 FF 49 08",
};
/// A reference added to a counted object of the player (`lock inc [object+8]; ret`).
pub const ADD_REF: Code = Code {
    name: "a player object's added reference",
    rva: 0x503_E5B0,
    bytes: "F0 FF 41 08 C3",
};
/// A counted object of the player released (the loader's state the instance making takes).
pub const STATE_RELEASE: Code = Code {
    name: "a player state's release",
    rva: 0x503_E5C0,
    bytes: "F0 FF 49 08 74 01 C3",
};
/// A managed value let go: `fn(value, data)`, for a value whose type has the managed bit
/// ([`value::MANAGED`]): what the instance making does after its variable sets.
pub const VALUE_RELEASE: Code = Code {
    name: "a player value's release",
    rva: 0xEA_EC00,
    bytes: "56 57 48 83 EC 28 B8 8F 00 00 00",
};
/// The manager's getter, `mov rax, [rip + ...]; ret`: its bytes fix [`MANAGER`].
pub const MANAGER_GETTER: Code = Code {
    name: "the Scaleform manager's getter",
    rva: 0x59_D4A0,
    bytes: "48 8B 05 01 D7 3F 09 C3",
};
/// The UI's size getter, two `mov eax, [rip + ...]` stores: its bytes fix [`UI_SIZE`].
pub const UI_SIZE_GETTER: Code = Code {
    name: "the UI size getter",
    rva: 0xCA_B820,
    bytes: "8B 05 FE C0 62 08 89 02 8B 05 FA C0 62 08 41 89 00 C3",
};
/// A store slot from a request record: `fn(request, out: *mut u32)` (the low 22 bits are the
/// slot; all set is none).
pub const REQUEST_SLOT: Code = Code {
    name: "a movie request's store slot",
    rva: 0x172_3240,
    bytes: "41 56 56 57 53 48 83 EC 38 48 8D 79",
};

/// Every function of the game this module calls or relies on.
pub const ALL: [&Code; 14] = [
    &LOAD,
    &REGISTER,
    &UNREGISTER,
    &BUILD,
    &COMMAND_SIZE,
    &THREAD_ID,
    &MOVIE_RELEASE,
    &DEFINITION_RELEASE,
    &ADD_REF,
    &STATE_RELEASE,
    &VALUE_RELEASE,
    &MANAGER_GETTER,
    &UI_SIZE_GETTER,
    &REQUEST_SLOT,
];

/// The Scaleform manager: a pointer in the image's data (set at `+0x5BB0C00`).
pub const MANAGER: u64 = 0x999_ABA8;
/// The UI's size, two `u32` (width, height) in the image's data: 3840 x 2160 in the dump, the
/// viewport every movie of the game had.
pub const UI_SIZE: u64 = 0x92D_7924;
/// The movie store, an object in the image's data (built at `+0x5C6C4C0`, type id 0x42).
pub const STORE: u64 = 0xAB4_2F70;

/// A class's table of functions in the image and one slot of it, with the function it must hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub name: &'static str,
    pub table: u64,
    pub slot: u64,
    pub function: u64,
}

/// The movie instance's class table.
pub const MOVIE_TABLE: u64 = 0x663_6AC0;
/// The ActionScript 3 root's class table (the movie's root, [`super::movie::layout::ROOT`]).
pub const ROOT_TABLE: u64 = 0x663_E450;
/// The movie definition's class table.
pub const DEFINITION_TABLE: u64 = 0x663_66F0;
/// The game's drawable class table (the one ours copies two slots of).
pub const DRAWABLE_TABLE: u64 = 0x61B_4FA0;
/// The loader holder's class table (the manager's and the store's loader).
pub const LOADER_TABLE: u64 = 0x663_64D0;

const fn slot(name: &'static str, table: u64, slot: u64, function: u64) -> Slot {
    Slot {
        name,
        table,
        slot,
        function,
    }
}

/// The movie's definition (`fn(movie) -> definition`, no reference added).
pub const MOVIE_DEFINITION: Slot = slot("movie: definition", MOVIE_TABLE, 0x08, 0x552_D230);
/// Set the viewport (`fn(movie, *const Viewport)`).
pub const MOVIE_SET_VIEWPORT: Slot = slot("movie: set viewport", MOVIE_TABLE, 0x60, 0x13C_BCA0);
/// Advance (`fn(movie, seconds: f32, catch_up_frames: u32, capture: u8) -> f32`).
pub const MOVIE_ADVANCE: Slot = slot("movie: advance", MOVIE_TABLE, 0xB0, 0x518_89F0);
/// Capture for the render thread (`fn(movie, on_change_only: u8) -> capture`).
pub const MOVIE_CAPTURE: Slot = slot("movie: capture", MOVIE_TABLE, 0xB8, 0x515_9190);
/// The thread that captures (`fn(movie, thread)`; 0 lets go), as the game's movie lock does.
pub const MOVIE_CAPTURE_THREAD: Slot = slot("movie: capture thread", MOVIE_TABLE, 0xC8, 0x5F1_AF30);
/// Shut its rendering down (`fn(movie, wait: u8)`).
pub const MOVIE_SHUTDOWN: Slot = slot("movie: shut rendering down", MOVIE_TABLE, 0xD8, 0x5E5_77D0);
/// The background's alpha (`fn(movie, alpha: f32)`).
pub const MOVIE_BACKGROUND_ALPHA: Slot =
    slot("movie: background alpha", MOVIE_TABLE, 0x100, 0x20F_FB00);
/// A setting the game's instance making sets to 0 (`fn(movie, value: u32)`, kept at most 6;
/// what it means is not traced).
pub const MOVIE_SETTING: Slot = slot("movie: setting 0x150", MOVIE_TABLE, 0x150, 0x45B_CF80);
/// Set a variable (`fn(root, path, *const Value, kind: u32) -> u8`; kind 1, sticky, as the game's
/// wrapper `+0x1BE51E0` passes).
pub const ROOT_SET: Slot = slot("root: set variable", ROOT_TABLE, 0x188, 0x1BE_5200);
/// Get a variable (`fn(root, *mut Value, path) -> u8`).
pub const ROOT_GET: Slot = slot("root: get variable", ROOT_TABLE, 0x190, 0x124_A7B0);
/// Invoke a method (`fn(root, path, *mut Value, *const Value, count: u32) -> u8`).
pub const ROOT_INVOKE: Slot = slot("root: invoke", ROOT_TABLE, 0x1C8, 0x45F_7ED0);
/// The definition's frame rate (`fn(definition) -> f32`).
pub const DEFINITION_FRAME_RATE: Slot =
    slot("definition: frame rate", DEFINITION_TABLE, 0x48, 0x552_D210);
/// Make an instance (`fn(definition, *const MemoryParams, first_frame: u8, action_control,
/// queue) -> movie`, a new reference).
pub const DEFINITION_CREATE: Slot = slot(
    "definition: create instance",
    DEFINITION_TABLE,
    0xC0,
    0x172_3320,
);
/// The loader's state of a kind, a reference added (`fn(holder, kind: u32) -> state`).
pub const LOADER_STATE: Slot = slot("loader: state", LOADER_TABLE, 0x18, 0xEA_AE80);
/// The game drawable's build and size, which ours takes over.
pub const DRAWABLE_BUILD: Slot = slot(
    "drawable: build",
    DRAWABLE_TABLE,
    super::draw::SLOT_BUILD,
    BUILD.rva,
);
pub const DRAWABLE_SIZE: Slot = slot(
    "drawable: size",
    DRAWABLE_TABLE,
    super::draw::SLOT_SIZE,
    COMMAND_SIZE.rva,
);

/// Every class slot this module calls through or copies.
pub const SLOTS: [&Slot; 17] = [
    &MOVIE_DEFINITION,
    &MOVIE_SET_VIEWPORT,
    &MOVIE_ADVANCE,
    &MOVIE_CAPTURE,
    &MOVIE_CAPTURE_THREAD,
    &MOVIE_SHUTDOWN,
    &MOVIE_BACKGROUND_ALPHA,
    &MOVIE_SETTING,
    &ROOT_SET,
    &ROOT_GET,
    &ROOT_INVOKE,
    &DEFINITION_FRAME_RATE,
    &DEFINITION_CREATE,
    &LOADER_STATE,
    &DRAWABLE_BUILD,
    &DRAWABLE_SIZE,
    &MOVIE_TABLE_SLOT_CHECK,
];

/// The movie table's first slot, checked so that a table moved as a whole is noticed too.
const MOVIE_TABLE_SLOT_CHECK: Slot = slot("movie: release slot", MOVIE_TABLE, 0x10, 0x45B_BC80);

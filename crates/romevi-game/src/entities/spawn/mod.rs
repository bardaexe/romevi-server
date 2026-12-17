// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Making peds, vehicles and objects of the framework's own (the other players' stand-ins, the
//! shared world's copies), giving a ped a weapon, and the block the game's one animation native
//! takes ([`ScriptedAnim`]).
//!
//! GTA VI has no `CREATE_PED`, `CREATE_OBJECT` that gives an object, or `GIVE_WEAPON_TO_PED`.
//! Its scripts create an entity through an async native (`VI_CREATE_PED_ASYNC`,
//! `VI_CREATE_VEHICLE_ASYNC`, `VI_CREATE_OBJECT_ASYNC`), and give an item through
//! `VI_GIVE_ITEM_TO_PED_ASYNC`, each of which returns a task; the entity is in the task once the
//! game finishes it, some frames later (a give has none). Each call needs the calling script
//! program's token for the game's create task type, and the task must be held by a strong
//! handle until it is done, or the script runtime reclaims it. An early release corrupts the
//! game's heap, so a task that never finishes stays held (a small leak, at most once per
//! [`MAX_FRAMES`]).
//!
//! The recipe (cells, task types, the token's place, the strong-handle helpers and the task's
//! layout) is vicehook's, found for this build (MIT, Ethan Aldrich: `external/vicehook`,
//! `docs/SPAWNING.md` and `src/spawn.cpp`). Here every read goes through [`Image::read_into`]
//! and every call into the engine through [`crate::guard`], so a wrong guess fails the creation
//! instead of the game.
//!
//! **Which program.** The game finds "the calling script program" through the worker thread's
//! script context (`[block + 0x1478]`, the context the scope put there), whose method at
//! `+0x20` (`+0x3DD2E0`) walks the context's stack of script frames down from `[ctx + 0x48]` to
//! the first live one (`[frame + 0x18]` not 0) and gives its program (`[frame + 8]`). The
//! create and give natives call it themselves to turn the token into a task type (`+0x192D3C0`,
//! `+0x4BEC380`). A scope the framework enters runs no script code: the context's stack is empty
//! there (read in the dump: `[ctx + 0x48]` is the stack's base less one frame, and below it lies
//! whatever memory comes before), so the walk finds no program, or a stale one, and faults or
//! answers nonsense. Vicehook's calls ran inside a script's own native call, where a frame was
//! live. So here the program is the framework's own script thread's ([`script::field::PROGRAM`],
//! the same for whichever OS thread ticks), and for the length of the native call the context
//! is given one frame of that program ([`ScriptFrame`]) and its old top back afterwards.
//!
//! **Which handle table.** A pinned task is held in the strong-handle table of handle mode 2:
//! the pin helper selects it (`+0x644B10` with mode 2 puts `[+0xABC3B80 + 0xA0 + 2 * 8]` in the
//! thread's block at `+0x1470` for the length of the pin), so a task is read back through that
//! table ([`HANDLES`]), not through whatever the polling thread's block holds then.
//!
//! None of this was tried in the game by ROME VI yet: see `docs/framework/README.md`.
//!
//! [`Image::read_into`]: crate::image::Image::read_into
//! [`script::field::PROGRAM`]: crate::script::field::PROGRAM

mod create;
mod objects;
mod peds;
#[cfg(test)]
mod tests;
mod vehicles;

pub use create::*;
pub use objects::*;
pub use peds::*;
pub use vehicles::*;

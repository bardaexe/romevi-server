// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/crashfix.rs` (`apply`) and `docs/history/native-crash-guards.md`. Changed by
// the ROME VI contributors, 2026: the guards are put in from the game image ROME VI attached,
// and what came of each is returned for the framework's log; the engine's guards (`engine.rs`),
// the gearbox natives' guards (`gearbox.rs`), the maximum health's (`ped_health.rs`) and the
// continued start's (`forced_save.rs`, with the probe's word only), written by the ROME VI
// contributors, are put in after them; the new object's component copy (`new_object.rs`, written
// by the ROME VI contributors) goes in after them, by changing where two calls go
// (`near_calls.rs`). The far grid's change (`far_grid.rs`, from FasterMP's
// `mods/sixm/src/far_grid.rs`) follows it, and the room for archetype files (`type_files.rs`,
// written by the ROME VI contributors) after it. The guards put in by a near jump
// (`missing_parts.rs` and the files it lists, written by the ROME VI contributors) are last. The
// far world's rules (`far_world.rs`, from FasterMP's `mods/sixm/src/stock_world.rs`) are not put
// in here: the framework asks for them once a frame while a server declares a far map.

//! Guards for faults in the game itself: about forty places where the game reads through a
//! pointer without looking, each found in crash reports with other players' people and cars
//! about (FasterMP's notes, December 2026). Each place's code is replaced by a jump to a stub
//! that makes the check the game leaves out and, where the pointer is missing, takes the
//! function's own way out (its failure path, its cleanup, its "nothing" answer). Nothing is
//! invented: a missing object is never replaced by a made-up one.
//!
//! - Every guard requires the exact original bytes of this build at its site (and at the ways
//!   out it jumps to); anything else is left as it is and the guard is skipped.
//! - The stubs live on memory of their own for the rest of the process, so a reload of the
//!   framework cannot pull code from under a thread that is in one; a reload finds the jump
//!   there and leaves it.
//! - The jump is written while every other thread of the process is stopped and none is inside
//!   the bytes it replaces (`patch`).
//!
//! One fault is not a crash but a standstill near the edge of the world: eight bytes of the game's
//! own function are changed for it, with no stub (`far_grid`).
//!
//! One fault no stub can guard, a read through a list pointer that is not null but points at
//! nothing, is taken by an exception handler instead (`scan_list`).
//!
//! The stubs are tested by running them (`stub_tests`); whether each guard keeps the game
//! running where it crashed before can only be seen in the game.

mod checked;
pub mod code;
mod commands;
mod creation;
mod dependencies;
pub mod engine;
mod entity_parts;
mod far_grid;
pub mod far_world;
mod forced_save;
mod gearbox;
mod handles;
mod instances;
mod job_waits;
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) mod kernel;
mod listeners;
pub mod live;
mod loading;
pub mod missing_parts;
mod near_calls;
mod near_jumps;
mod new_object;
mod owners;
mod part_layers;
mod parts;
pub mod patch;
mod ped_arrays;
mod ped_health;
mod ped_parts;
#[cfg(all(windows, target_arch = "x86_64"))]
mod peers;
pub mod place;
mod plausible;
mod prop_holder;
mod reread;
mod scan_list;
mod sites;
mod streams;
mod teardown;
mod timed_values;
mod title;
mod type_files;
mod update;
mod vehicle;
mod world;

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod engine_tests;
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod gearbox_tests;
#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod missing_parts_tests;
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod ped_health_tests;
#[cfg(all(test, windows, target_arch = "x86_64"))]
mod stub_tests;

use crate::image::Image;

pub use place::Outcome;

/// Why the contact lists' guard is not in, when there is no memory for its locks.
const NO_LOCKS: &str = "no memory for its locks";
/// Why the continued start's guard is not in without the development probe's word.
const PROBE_ONLY: &str = "only with the development probe's word forced-save";

/// Puts every guard in, over the game the runtime mapped; what came of each, by name, in the
/// order they were tried. Call once, while patches may be placed ([`live`]).
pub fn install(image: &Image) -> Vec<(&'static str, Outcome)> {
    let base = image.base as usize;
    let read = |at: usize, out: &mut [u8]| image.read_into(at as u64, out);
    let helpers = sites::Helpers {
        sleep: os::sleep(),
        locks: os::locks(),
    };
    let counters = engine::counters();
    let mut done = Vec::new();
    let all = sites::first(base)
        .into_iter()
        .chain(sites::later(base, &helpers))
        .chain(engine::engine(base, image.size as usize, counters))
        .chain(gearbox::gearbox(base))
        .chain(ped_health::ped_health(base));
    for site in all {
        done.push((site.name, put(&read, &site)));
    }
    if helpers.locks == 0 {
        for name in ["contacts given back", "owner map", "owner map reader"] {
            done.push((name, Outcome::Skipped(NO_LOCKS)));
        }
    }
    if counters == 0 {
        for name in engine::COUNTING {
            done.push((name, Outcome::Skipped(engine::NO_COUNTERS)));
        }
    }
    let continued = forced_save::forced_save(base);
    done.push((
        continued.name,
        if crate::probe::forced_save() {
            put(&read, &continued)
        } else {
            Outcome::Skipped(PROBE_ONLY)
        },
    ));
    done.push(("target-scan list", scan_list::install(base, &read)));
    done.push((engine::NEW_OBJECT, new_object::install(base, &read)));
    done.push(("far grid cell", far_grid::install(base, &read)));
    done.push((type_files::NAME, type_files::install(base, &read)));
    done.extend(missing_parts::install(
        base,
        image.size as usize,
        &read,
        counters,
        helpers.sleep,
    ));
    done
}

/// Puts one guard in, if the bytes around it are this build's too.
fn put(read: patch::Read<'_>, site: &sites::Site) -> Outcome {
    let around = site
        .context
        .iter()
        .all(|(at, bytes)| place::code(read, *at, bytes.len()) == *bytes);
    if !around {
        return Outcome::Skipped("the code around it is not as expected");
    }
    place::install(read, site.at, &site.expect, site.len, &site.stub)
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use std::ffi::c_void;

    use crate::guards::kernel::{self, READWRITE};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> usize;
    }

    /// `Sleep` in kernel32 itself, not a thunk of this DLL's, so a stub calling it outlives a
    /// reload of the framework.
    pub(super) fn sleep() -> usize {
        // SAFETY: lookups by NUL-terminated names; kernel32 is loaded in every process.
        unsafe {
            let kernel = GetModuleHandleA(c"kernel32.dll".as_ptr().cast());
            if kernel.is_null() {
                return 0;
            }
            GetProcAddress(kernel, c"Sleep".as_ptr().cast())
        }
    }

    /// The guards' locks (the contact lists', the owner map's): zeroed memory of their own, for
    /// as long as the game runs.
    pub(super) fn locks() -> usize {
        if sleep() == 0 {
            return 0;
        }
        let size = super::sites::LOCK_WORDS * size_of::<u32>();
        // New memory of our own, zeroed by the system, never freed.
        kernel::allocate(size, READWRITE) as usize
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    pub(super) fn sleep() -> usize {
        0
    }
    pub(super) fn locks() -> usize {
        0
    }
}

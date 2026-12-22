// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's Scaleform player, driven by the framework: a movie of ours loaded by the game's own
//! loader, made into an instance of its own, advanced and captured on the framework's thread, and
//! drawn by the game's renderer through the game's own list of movies to draw
//! (`docs/design/GFX.md`; `docs/design/KEY-PROMPTS.md` for the loader's `memory:` addresses).
//!
//! Nothing here is ported: it only calls the game's functions, at the offsets below, read from the
//! supported build (`crate::image::SUPPORTED_BLAKE3`) and checked against a memory dump of it.
//! [`find`] checks every function's first bytes and every class slot's function before anything is
//! called, and names the first that does not hold.
//!
//! - [`movie`]: load a movie from bytes, make an instance, advance, capture, set and get variables,
//!   invoke methods, release.
//! - [`draw`]: a drawable of ours in the game's list, so the game's render thread draws our
//!   movie's captures inside its own frame, at an order among the game's movies.
//! - [`builtin`]: a movie the game's store already loaded, found by name (for the probe only).
//! - [`value`]: the player's 0x30-byte value, to and from plain values.
//!
//! What is known and what is not is in `docs/design/GFX.md`; nothing here was tried in the game.

pub mod builtin;
pub mod draw;
mod known;
pub mod movie;
pub mod value;

pub use known::*;

#[cfg(test)]
mod tests;

use crate::image::Image;
use crate::ui::code;

/// What [`find`] found missing; nothing was called.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Missing {
    #[error("{name} (+{rva:#X}) does not start with the bytes it should")]
    Code { name: &'static str, rva: u64 },
    #[error("{name}: slot {slot:#X} of the class table +{table:#X} does not hold +{function:#X}")]
    Slot {
        name: &'static str,
        table: u64,
        slot: u64,
        function: u64,
    },
}

/// The engine of this game, every function and slot checked.
#[derive(Clone, Copy)]
pub struct Engine {
    pub(crate) image: &'static Image,
}

impl Engine {
    /// The address of an offset of the image.
    pub fn at(&self, offset: u64) -> u64 {
        self.image.at(offset)
    }

    pub fn image(&self) -> &'static Image {
        self.image
    }
}

/// Whether the slot holds its function in the running image.
pub fn slot_holds(image: &Image, slot: &Slot) -> bool {
    image
        .read_u64(image.at(slot.table + slot.slot))
        .is_some_and(|held| held == image.at(slot.function))
}

/// Check every function and slot; the engine, or the first that does not hold (each is logged
/// once by the check of functions).
pub fn find(image: &'static Image) -> Result<Engine, Missing> {
    if !code::all_hold(image, &ALL) {
        let missing = ALL
            .iter()
            .find(|function| {
                !code::matches(function, |rva, out| image.read_into(image.at(rva), out))
            })
            .map_or(LOAD, |function| **function);
        return Err(Missing::Code {
            name: missing.name,
            rva: missing.rva,
        });
    }
    if let Some(slot) = SLOTS.iter().find(|slot| !slot_holds(image, slot)) {
        return Err(Missing::Slot {
            name: slot.name,
            table: slot.table,
            slot: slot.slot,
            function: slot.function,
        });
    }
    Ok(Engine { image })
}

struct Body<'a> {
    body: &'a mut dyn FnMut(),
}

unsafe extern "C" fn run_body(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `Body` on `guarded`'s stack, alive through the call.
    unsafe { ((*argument.cast::<Body>()).body)() }
}

/// Run `body` inside the guard: a hardware fault ends the body (and is returned) instead of the
/// game. A fault may leave a lock of the game's held: the caller stops using the engine.
///
/// # Safety
/// `body` calls only functions of the game this module checked, with what they take, on a
/// thread they may run on.
pub(crate) unsafe fn guarded(body: &mut dyn FnMut()) -> Result<(), crate::image::guard::Fault> {
    let mut call = Body { body };
    // SAFETY: the caller's promise; `call` lives on this frame through the guarded call.
    unsafe { crate::guard::call(run_body, (&raw mut call).cast()) }
}

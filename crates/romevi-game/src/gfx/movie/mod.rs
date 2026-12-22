// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A movie of ours in the game's player: loaded from bytes with the store's loader, made into an
//! instance with the steps of the game's own instance making (`+0x1722DD0`, `+0x40420F0`), but
//! without the game's wrapper class (whose request record expects a store entry) and without the
//! external interface (a movie of ours calls nothing). Advanced, captured, written and read on
//! one thread, the one that holds it ([`Movie::hold`]).
//!
//! Every function is `unsafe`: each says its thread. A fault inside the player ends the call
//! with [`Failure::Fault`]; the movie should then be left alone.

use std::ffi::{CStr, CString};

/// Offsets in the game's objects.
pub mod layout {
    /// The movie's ActionScript root.
    pub const ROOT: u64 = 0x18;
    /// The root's ActionScript version byte: [`AS3`] for ActionScript 3.
    pub const AVM_VERSION: u64 = 0x20;
    pub const AS3: u8 = 2;
    /// The manager's heap settings for movies (a pointer), its loader holder, its first command
    /// queue.
    pub const MANAGER_HEAP_SETTINGS: u64 = 0x48;
    pub const MANAGER_LOADER: u64 = 0x88;
    pub const MANAGER_QUEUE: u64 = 0x98;
    /// The store's loader holder (the same object as the manager's in the dump).
    pub const STORE_LOADER: u64 = 0xB8;
    /// The loader holder's loader and its load flags (u32).
    pub const HOLDER_LOADER: u64 = 0x08;
    pub const HOLDER_FLAGS: u64 = 0x18;
}

/// The kind of loader state the instance making takes: the action control.
const ACTION_CONTROL: u32 = 3;
/// Frames the player may catch up in one advance, as the game passes.
const CATCH_UP_FRAMES: u32 = 2;
/// [`super::ROOT_SET`]'s kind: sticky, as the game's wrapper passes.
const SET_STICKY: u32 = 1;
/// The bytes of the heap settings [`memory_params`] reads, and of the parameters it writes.
pub const HEAP_SETTINGS_BYTES: usize = 0x50;
pub const PARAMS_BYTES: usize = 0x48;
/// What the instance making writes in the parameters' third word (`+0x1722DD0` after
/// `+0x1723180`).
const PARAMS_THIRD_WORD: u64 = 0x10;
/// The store slot of a movie that has none (a movie of ours).
const NO_STORE_SLOT: i64 = -1;
/// The player's variables the game sets on every instance of an ActionScript 3 movie.
const EXTENSIONS: [&CStr; 2] = [
    c"scaleform.gfx.Extensions.noInvisibleAdvance",
    c"scaleform.gfx.Extensions.enabled",
];

/// Why a step did not happen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("the Scaleform manager is not up yet")]
    NoManager,
    #[error("the movie store has no loader")]
    NoLoader,
    #[error("the loader did not take the movie")]
    NotLoaded,
    #[error("the definition made no instance")]
    NoInstance,
    #[error("the movie's {0} is not of the class it should be")]
    UnknownClass(&'static str),
    #[error("the movie is not ActionScript 3 (the game's player has no ActionScript 2)")]
    NotActionScript3,
    #[error("the path is not a C string")]
    BadPath,
    #[error("a fault {code:#X} at {at:#X} inside the player")]
    Fault { code: u32, at: u64 },
}

impl From<crate::image::guard::Fault> for Failure {
    fn from(fault: crate::image::guard::Fault) -> Self {
        Self::Fault {
            code: fault.code,
            at: fault.at,
        }
    }
}

/// The player's viewport (0x34 bytes), as the game's `+0x13CBA40` fills it: the buffer's size, the
/// movie's rectangle in it, no scissor, no flags, scale and aspect 1.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub buffer: [i32; 2],
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub scissor: [i32; 4],
    pub flags: u32,
    pub scale: f32,
    pub aspect: f32,
}

const _: () = assert!(std::mem::size_of::<Viewport>() == 0x34);

impl Viewport {
    /// The rectangle `(x, y, width, height)`, parts of the buffer (0 to 1), in a buffer of
    /// `buffer` pixels; at least one pixel wide and high.
    pub fn of(buffer: [u32; 2], rect: [f32; 4]) -> Self {
        let pixels = |part: f32, of: u32| (part.clamp(0.0, 1.0) * of as f32).round() as i32;
        let [x, y, width, height] = rect;
        let size = |part: f32, of: u32| pixels(part, of).max(1);
        Self {
            buffer: [buffer[0] as i32, buffer[1] as i32],
            left: pixels(x, buffer[0]),
            top: pixels(y, buffer[1]),
            width: size(width, buffer[0]),
            height: size(height, buffer[1]),
            scissor: [0; 4],
            flags: 0,
            scale: 1.0,
            aspect: 1.0,
        }
    }
}

/// A movie definition, one reference of ours.
#[derive(Debug, PartialEq, Eq)]
pub struct Definition(pub u64);

/// A movie instance, one reference of ours, and its root.
#[derive(Debug, PartialEq, Eq)]
pub struct Movie {
    pub address: u64,
    pub root: u64,
}

/// The instance parameters the game's `+0x1723180` builds from the manager's heap settings, for a
/// movie with no store slot.
pub fn memory_params(settings: &[u8; HEAP_SETTINGS_BYTES]) -> [u8; PARAMS_BYTES] {
    let word = |at: usize| u32::from_le_bytes(settings[at..at + 4].try_into().expect("4 bytes"));
    let mut params = [0u8; PARAMS_BYTES];
    params[0x00..0x04].copy_from_slice(&(word(0x08) | 1).to_le_bytes());
    params[0x04..0x08].copy_from_slice(&word(0x0C).to_le_bytes());
    params[0x08..0x10].copy_from_slice(&PARAMS_THIRD_WORD.to_le_bytes());
    params[0x10..0x18].copy_from_slice(&settings[0x18..0x20]);
    params[0x18..0x20].copy_from_slice(&NO_STORE_SLOT.to_le_bytes());
    params[0x20..0x40].copy_from_slice(&settings[0x28..0x48]);
    params[0x40..0x48].copy_from_slice(&settings[0x48..0x50]);
    params
}

/// The address text the game's file opener reads a movie in memory from.
pub fn address_text(bytes: &[u8], tag: &str) -> Option<CString> {
    CString::new(format!(
        "memory:${:016X},{},0:romevi:gfx:{tag}",
        bytes.as_ptr().addr(),
        bytes.len()
    ))
    .ok()
}

mod calls;
mod make;
pub use calls::*;
pub use make::{instance, load};

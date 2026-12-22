// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Textures of our own in the game's texture stores: the class of a texture ([`class`]), its
//! console layout ([`tile`], ported), the store file ([`etpf`]) and the alias table that binds
//! names to it ([`edup`]); what the game is asked to do with them, one step a frame
//! ([`routes`], tested against a fake game), the game's side ([`live`]) and the addresses
//! ([`code`]). `docs/design/GAME-TEXTURES.md` explains the formats.

pub mod class;
pub mod code;
pub mod edup;
pub mod etpf;
pub mod live;
pub mod routes;
pub mod tile;

pub use routes::{AliasFile, Binding, Progress, Routes, StoreFile, Wanted};

use crate::image::Image;

/// One step towards `wanted`, under the native lock, on the framework's script thread;
/// `watch` when a second has passed since the last watch.
///
/// # Safety
/// On the framework's script thread, inside its scope (the features' tick).
pub unsafe fn step(
    image: &Image,
    routes: &mut Routes,
    wanted: &Wanted<'_>,
    watch: bool,
) -> Progress {
    let mut progress = Progress::Waiting;
    let mut body = || {
        progress = match live::Live::open(image) {
            Ok(mut game) => routes.step(&mut game, wanted, watch),
            Err(routes::Gate::Wait) => Progress::Waiting,
            Err(routes::Gate::Refused(why)) => Progress::Refused(why),
        };
    };
    // SAFETY: the caller's promise; the body calls only checked functions.
    let ran = unsafe { crate::ui::under_native_lock(image, "loading texture stores", &mut body) };
    if ran {
        progress
    } else {
        Progress::Refused("the game faulted while loading a texture store")
    }
}

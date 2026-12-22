// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Scaleform movies in the game's own player. For now only the development probe, which answers
//! whether the game's player takes a movie of ours and draws it (`probe`).

pub(crate) mod probe;

/// The frame step of the game's movies: the probe's, when it is on.
///
/// # Safety
/// On the game's main thread, inside the framework's script scope (the frame's tick), after this
/// frame's in-game functions ran.
pub(crate) unsafe fn tick(in_world: bool) {
    // SAFETY: the caller's promise.
    unsafe { probe::tick(in_world) };
}

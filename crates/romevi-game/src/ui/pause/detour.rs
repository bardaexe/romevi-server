// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Replacing a function of the menu with one of ours that goes on into it.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::code::Detour;
use crate::callhook;
use crate::image::Image;

/// A replaced function: where it goes on (0 before it is in).
pub(super) struct Next(AtomicUsize);

impl Next {
    pub const fn new() -> Self {
        Self(AtomicUsize::new(0))
    }

    /// The address that runs the game's own function.
    pub fn address(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

/// Make `replacement` run in place of `detour`'s function; `next` is set first to what runs the
/// game's own.
///
/// # Safety
/// While the runtime attaches the framework, before any game thread runs; the function's bytes
/// were checked; `replacement` has its ABI and lives for the process.
pub(super) unsafe fn install(
    image: &Image,
    detour: &Detour,
    replacement: usize,
    next: &Next,
) -> Result<(), String> {
    // SAFETY: the caller's promise.
    unsafe {
        callhook::chain_detour(
            image.at(detour.code.rva) as usize,
            &detour.moved_bytes(),
            replacement,
            &next.0,
        )
    }
    .map(|_| ())
    .map_err(|error| format!("{}: {error}", detour.code.name))
}

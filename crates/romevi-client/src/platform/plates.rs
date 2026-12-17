// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The name plates of this frame: which players' names are drawn where. The game's frame works
//! them out (`crate::world::plates`) and the present draws them (`crate::pages::compose`), on
//! another thread: what passes between them is here.

use std::sync::Mutex;

/// One name over a player's head.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plate {
    pub(crate) name: String,
    /// The point above the head, as shares of the screen's width and height (0 to 1, from the
    /// top left).
    pub(crate) at: [f32; 2],
}

static PLATES: Mutex<Vec<Plate>> = Mutex::new(Vec::new());

/// This frame's plates, in place of the last frame's.
pub(crate) fn publish(plates: Vec<Plate>) {
    *PLATES.lock().unwrap_or_else(|e| e.into_inner()) = plates;
}

/// The plates to draw now.
pub(crate) fn current() -> Vec<Plate> {
    PLATES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

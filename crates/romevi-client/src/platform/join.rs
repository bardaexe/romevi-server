// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The join's loading screen, as the rest of the framework reads it: whether the framework's UI
//! is hidden (pages, pages in the world, plates, notices, the voice badge, and their input) and
//! whether the join spawn still arrives under the game's held loading screen. The join hold
//! (`crate::frame::join_hold`) decides; once per game run. A switch to another server
//! (`crate::frame::switch`) hides the UI the same way while its cover is up.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether the join hold runs (the development switch `ROMEVI_JOIN_HOLD` is not `0`).
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Whether the game's loading screen is still up for the join: the framework's UI is hidden.
static LOADING: AtomicBool = AtomicBool::new(false);
/// Whether a switch's cover is up: the framework's UI is hidden as under the loading screen.
static COVERED: AtomicBool = AtomicBool::new(false);

/// At attach: the join hold runs, and the UI is hidden until the loading screen comes down.
pub(crate) fn begin() {
    ENABLED.store(true, Ordering::Release);
    LOADING.store(true, Ordering::Release);
}

/// A join from single player, whose screen is the cover from the start: the join's spawn arrives as after a
/// switch (placed, landed, then answered).
pub(crate) fn begin_under_the_cover() {
    ENABLED.store(true, Ordering::Release);
}

/// The loading screen came down (or was never held): the UI is shown from now on.
pub(crate) fn shown() {
    LOADING.store(false, Ordering::Release);
}

/// Whether the join hold runs in this game.
pub(crate) fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

/// Whether the framework's UI is hidden and takes no input: the join's loading screen is up,
/// or a switch's cover.
pub(crate) fn hides_ui() -> bool {
    LOADING.load(Ordering::Acquire) || COVERED.load(Ordering::Acquire)
}

/// A switch's cover went up (`true`) or came down.
pub(crate) fn set_covered(covered: bool) {
    COVERED.store(covered, Ordering::Release);
}

/// Whether a switch's cover is up.
pub(crate) fn covered() -> bool {
    COVERED.load(Ordering::Acquire)
}

/// Whether the join spawn arrives under the loading screen, and its answer to the server waits
/// until the player sees the world.
pub(crate) fn loading() -> bool {
    LOADING.load(Ordering::Acquire)
}

/// For tests: hide the UI or show it.
#[cfg(test)]
pub(crate) fn set_loading(loading: bool) {
    LOADING.store(loading, Ordering::Release);
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The join's loading screen, as the rest of the framework reads it: whether the framework's UI
//! is hidden (pages, pages in the world, plates, notices, the voice badge, and their input) and
//! whether the join spawn still arrives under the game's held loading screen. The join hold
//! (`crate::frame::join_hold`) decides; once per game run. A switch to another server
//! (`crate::frame::switch`) hides the UI the same way while its cover is up.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Whether the join hold runs (the development switch `ROMEVI_JOIN_HOLD` is not `0`).
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Whether the game's loading screen is still up for the join: the framework's UI is hidden.
static LOADING: AtomicBool = AtomicBool::new(false);
/// Whether a switch's cover is up: the framework's UI is hidden as under the loading screen.
static COVERED: AtomicBool = AtomicBool::new(false);

/// Whether a resource has the loading screen up (`player.LoadingScreen:Show`): the UI is hidden the same way.
static KEPT: AtomicBool = AtomicBool::new(false);

/// What is drawn of the framework's own over a cover ([`cover`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cover {
    /// Its words, as a small line over the game's own loading screen.
    Line = 0,
    /// Its words on a plain cover over the whole picture: the game's loading screen is not up yet, or did
    /// not come.
    Plain = 1,
    /// Nothing any more: the camera is on its way down.
    Gone = 2,
}

static COVER: AtomicU8 = AtomicU8::new(Cover::Line as u8);

pub(crate) fn set_cover(cover: Cover) {
    COVER.store(cover as u8, Ordering::Release);
}

/// What is drawn over a cover now.
pub(crate) fn cover() -> Cover {
    match COVER.load(Ordering::Acquire) {
        1 => Cover::Plain,
        2 => Cover::Gone,
        _ => Cover::Line,
    }
}

/// Whether the plain cover hides the whole picture: the player sees nothing of the game, so it hears no key
/// of theirs.
pub(crate) fn hides_the_game() -> bool {
    covered() && cover() == Cover::Plain
}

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
/// or a switch's cover, or a resource's loading screen.
pub(crate) fn hides_ui() -> bool {
    [&LOADING, &COVERED, &KEPT]
        .into_iter()
        .any(|hidden| hidden.load(Ordering::Acquire))
}

/// A resource's loading screen went up (`true`) or is gone.
pub(crate) fn set_kept(kept: bool) {
    KEPT.store(kept, Ordering::Release);
}

/// Whether a resource has the loading screen up.
pub(crate) fn kept() -> bool {
    KEPT.load(Ordering::Acquire)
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

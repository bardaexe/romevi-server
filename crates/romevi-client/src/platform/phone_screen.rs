// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the game phone's own screen shows a resource's page (`dui:SetOnPhone`), as the rest
//! of the framework reads it. The pages' drawing (`crate::pages::compose`) decides, each frame;
//! the phone (`crate::world::phone`) holds the stock phone under the page while it does, so an
//! app the player cannot see does not open.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a page is on the phone's screen now.
static PAGE: AtomicBool = AtomicBool::new(false);

/// A page is on the phone's screen from now (true), or the screen is the game's (false).
pub(crate) fn set(on: bool) {
    PAGE.store(on, Ordering::Release);
}

/// Whether a page is on the phone's screen.
pub(crate) fn page() -> bool {
    PAGE.load(Ordering::Acquire)
}

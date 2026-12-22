// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A switch to another server asks for a fresh framework script thread (`crate::frame::switch`):
//! the frame driver (`crate::attach`) ends the old one after the frame and starts a new one at
//! the next, so what the game ties to the old thread goes with it.

use std::sync::atomic::{AtomicBool, Ordering};

/// A fresh script thread was asked for and not made yet.
static ASKED: AtomicBool = AtomicBool::new(false);

/// Ask for a fresh framework script thread after this frame.
pub(crate) fn ask() {
    ASKED.store(true, Ordering::Release);
}

/// Whether a fresh thread was asked for; the ask is taken.
pub(crate) fn take() -> bool {
    ASKED.swap(false, Ordering::AcqRel)
}

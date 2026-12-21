// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The DUI on the game phone's own screen (`dui:SetOnPhone`): one at a time, the newest of the
//! resource's in-game functions; `crate::pages::compose` draws it into the phone's screen.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::{Memory, duis};

/// The DUI on the phone's screen, 0 for none (DUIs count from 1).
static ON_PHONE: AtomicU32 = AtomicU32::new(0);

/// DUI `id` on the phone's screen (`on`; it replaces the one there), or off it.
pub(crate) fn phone(id: u32, on: bool) {
    if on && duis().contains_key(&id) {
        ON_PHONE.store(id, Ordering::Release);
    } else if !on {
        deleted(id);
    }
}

/// DUI `id` is off the phone's screen (it is going, or was taken off).
pub(super) fn deleted(id: u32) {
    let _ = ON_PHONE.compare_exchange(id, 0, Ordering::AcqRel, Ordering::Acquire);
}

/// The memory of the DUI on the phone's screen, if one is and its page answers.
pub(crate) fn on_phone() -> Option<Arc<Memory>> {
    let id = ON_PHONE.load(Ordering::Acquire);
    duis()
        .get(&id)
        .filter(|dui| !dui.held)
        .map(|dui| Arc::clone(&dui.memory))
}

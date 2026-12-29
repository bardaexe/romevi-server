// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Copies dropped while the game may still be creating them: handed over here by whoever drops one, and
//! followed until they are gone by the step that looks after people given up on (`world::look`).

use std::sync::{Mutex, MutexGuard, PoisonError};

use super::making::Body;

static DROPPED: Mutex<Vec<Body>> = Mutex::new(Vec::new());

fn waiting() -> MutexGuard<'static, Vec<Body>> {
    DROPPED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A copy of a shared entity or of another player's car dropped, whatever its making had come to:
/// one still being created is followed and deleted once it comes. A live one is the caller's.
pub(crate) fn dropped(body: Body) {
    if matches!(body, Body::Creating(..)) {
        waiting().push(body);
    }
}

/// Those handed over since the last time.
pub(crate) fn take() -> Vec<Body> {
    std::mem::take(&mut *waiting())
}

/// Whether one waits to be taken.
pub(crate) fn any() -> bool {
    !waiting().is_empty()
}

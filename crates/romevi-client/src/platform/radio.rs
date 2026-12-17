// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the server's own radio station is heard: the vehicles' frame (`crate::world::vehicles`)
//! writes the nearest car near tuned to it, and the station's page (`crate::pages::radio`) reads
//! it on the session thread.
use std::sync::{Mutex, PoisonError};

/// The nearest car near playing the server's station: its distance in metres, and whether the
/// player sits in it. None: no such car near.
static NEAREST: Mutex<Option<(f32, bool)>> = Mutex::new(None);

/// The vehicles' frame found this nearest car playing the server's station, or none.
pub(crate) fn set_nearest(nearest: Option<(f32, bool)>) {
    *NEAREST.lock().unwrap_or_else(PoisonError::into_inner) = nearest;
}

/// The nearest car playing the server's station, as the vehicles' frame last found it.
pub(crate) fn nearest() -> Option<(f32, bool)> {
    *NEAREST.lock().unwrap_or_else(PoisonError::into_inner)
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The DUIs' surfaces as a frame sees them.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::{ASPECT, Memory, camera, duis, space};

/// One DUI to draw this frame: its number, its memory, and its surfaces' corners in clip space
/// (none when none shows).
pub(crate) struct Drawn {
    pub(crate) id: u32,
    pub(crate) memory: Arc<Memory>,
    pub(crate) quads: Vec<[[f32; 4]; 4]>,
}

/// What the frame being drawn is seen from: the game's own viewport record, or where that does
/// not read, what its natives said.
pub(crate) fn seen_from(width: u32, height: u32) -> Option<space::View> {
    let aspect = width as f32 / height.max(1) as f32;
    ASPECT.store(aspect.to_bits(), Ordering::Release);
    romevi_game::image::Image::get()
        .and_then(romevi_game::viewport::drawn)
        .map(|eye| space::View::from(&eye))
        .or_else(|| camera::camera().map(|camera| camera.view(aspect)))
}

/// The DUIs to keep pictures of, with the surfaces seen from `view` (none without one). Those
/// with a surface in sight are marked drawn ([`super::watched`]).
pub(crate) fn drawn(view: Option<&space::View>) -> Vec<Drawn> {
    duis()
        .iter_mut()
        .filter(|(_, dui)| !dui.held)
        .map(|(id, dui)| {
            let quads: Vec<[[f32; 4]; 4]> = view.map_or_else(Vec::new, |view| {
                dui.surfaces
                    .values()
                    .filter_map(|quad| space::project(view, quad))
                    .collect()
            });
            dui.watched.drawn |= !quads.is_empty();
            Drawn {
                id: *id,
                memory: Arc::clone(&dui.memory),
                quads,
            }
        })
        .collect()
}

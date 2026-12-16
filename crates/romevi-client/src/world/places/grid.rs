// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The grid the fog pass walks, in world metres. The game's scripts reveal and test points from
//! x -9700 to 2800 and y -8300 to 9000; the grid reaches well past them on every side. A point
//! outside every region of the fog reads as revealed and costs one call. The fog is kept by
//! region, not by small tile, so one point in a region opens all of it: if patches of fog are
//! left, halve [`STEP`].

pub const X_FROM: i32 = -12_000;
pub const X_TO: i32 = 6_000;
pub const Y_FROM: i32 = -11_000;
pub const Y_TO: i32 = 12_000;
pub const STEP: i32 = 150;
/// Points tested a frame, so no frame is long.
pub const PER_FRAME: usize = 150;

pub fn columns() -> usize {
    ((X_TO - X_FROM) / STEP) as usize + 1
}

pub fn rows() -> usize {
    ((Y_TO - Y_FROM) / STEP) as usize + 1
}

/// The points of the grid.
pub fn points() -> usize {
    columns() * rows()
}

/// Point `index` (row by row), none past the last.
pub fn point(index: usize) -> Option<(f32, f32)> {
    if index >= points() {
        return None;
    }
    let column = (index % columns()) as i32;
    let row = (index / columns()) as i32;
    Some((
        (X_FROM + column * STEP) as f32,
        (Y_FROM + row * STEP) as f32,
    ))
}

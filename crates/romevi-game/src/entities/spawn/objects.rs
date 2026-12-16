// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Objects: the cells that create one.

/// The cells `VI_CREATE_OBJECT_ASYNC` takes, as the game's own calls give them (vicehook's
/// `spawnObject`, which made objects in the game): the model key, the position, false, true,
/// (unread), false, false, 0, the cancel token (0) and the task type's token.
pub fn object_cells(model: u64, position: [f32; 3], token: u32) -> [u64; 11] {
    let float = |value: f32| u64::from(value.to_bits());
    [
        model,
        float(position[0]) | float(position[1]) << 32,
        float(position[2]),
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        u64::from(token),
    ]
}

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Vehicles: the cells that create one.

/// The cells `VI_CREATE_VEHICLE_ASYNC` takes: a 96-byte block as the game's own calls fill it
/// (model at +0x00, -1 at +0x1C, position at +0x20, heading at +0x30, flags 0x10100 at +0x38,
/// -1.0 at +0x54), then the cancel token (0) and the task type's token.
pub fn vehicle_cells(model: u64, position: [f32; 3], heading: f32, token: u32) -> [u64; 14] {
    let float = |value: f32| u64::from(value.to_bits());
    let mut cells = [0u64; 14];
    cells[0] = model;
    cells[3] = 0xFFFF_FFFF_0000_0000;
    cells[4] = float(position[0]) | float(position[1]) << 32;
    cells[5] = float(position[2]);
    cells[6] = float(heading);
    cells[7] = 0x10100;
    cells[10] = 0xBF80_0000_0000_0000;
    cells[13] = u64::from(token);
    cells
}

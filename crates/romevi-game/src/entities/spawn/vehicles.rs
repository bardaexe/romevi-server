// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Vehicles: the cells that create one.

/// Cell 3 of the block: -1 in its high half (`+0x1C`).
const MINUS_ONE_AT_1C: u64 = 0xFFFF_FFFF_0000_0000;
/// Cell 7 of the block: the flags at `+0x38`, as the game's own calls give them.
const CREATE_FLAGS: u64 = 0x10100;
/// Cell 10 of the block: -1.0 (f32) in its high half (`+0x54`).
const MINUS_ONE_FLOAT_AT_54: u64 = 0xBF80_0000_0000_0000;

/// The cells `VI_CREATE_VEHICLE_ASYNC` takes: a 96-byte block as the game's own calls fill it
/// (model at +0x00, -1 at +0x1C, position at +0x20, heading at +0x30, flags 0x10100 at +0x38,
/// -1.0 at +0x54), then the cancel token (0) and the task type's token.
pub fn vehicle_cells(model: u64, position: [f32; 3], heading: f32, token: u32) -> [u64; 14] {
    let float = |value: f32| u64::from(value.to_bits());
    let mut cells = [0u64; 14];
    cells[0] = model;
    cells[3] = MINUS_ONE_AT_1C;
    cells[4] = float(position[0]) | float(position[1]) << 32;
    cells[5] = float(position[2]);
    cells[6] = float(heading);
    cells[7] = CREATE_FLAGS;
    cells[10] = MINUS_ONE_FLOAT_AT_54;
    cells[13] = u64::from(token);
    cells
}

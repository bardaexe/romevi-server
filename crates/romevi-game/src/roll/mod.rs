// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commits dc54648c and 7f158665:
// the combat roll's pose (`mods/sixm/src/tumble.rs`). Changed by the ROME VI contributors,
// 2026: no hook of its own: each frame's pose is worked out on the frame tick and written by
// the pose hooks as the local player's own target (`crate::pose::target`), the whole body
// turning with the bone shared by the torso and the hips; the game's places come in as values;
// the post-compose correction of the whole skeleton (`pose/whole.rs`) and the diagnostics are
// not taken.

//! The pose of a combat roll: the local player's body tumbling over, worked out from their own
//! skeleton.
//!
//! - [`limbs`]: the arms and legs, found by their lengths.
//! - [`torso`]: the back, the chin, the bone the whole body turns with, the level directions.
//! - [`keys`]: the roll's shape over its second.
//! - [`rig`]: each moment's joints and the whole body's turn.
//! - `tumble`: the roll from its start: [`Tumble`].
//! - [`glide`]: how the roll carries the body along the ground, and where it stops.
//!
//! [`Tumble::begin`] takes the body as it is when the roll starts; [`Tumble::pose`] gives each
//! moment's turns (bones' local turns, as the pose data holds them) and how much of them shows.

pub mod glide;
pub mod keys;
pub mod limbs;
pub mod rig;
pub mod torso;
mod tumble;
pub mod vector;

#[cfg(test)]
mod tests;

pub use tumble::{Posed, Remembered, Tumble};

// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's image in memory: the build it is, reading and writing it, guarded calls into
//! it, the locks it shares with the game's threads, and repairs of its code.

pub mod guard;
// The folder is named after its main file.
#[allow(clippy::module_inception)]
mod image;
pub mod lock;
pub mod memory;
pub mod repair;

pub use self::image::*;

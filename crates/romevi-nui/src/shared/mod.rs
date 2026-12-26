// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game and the host share: the pipes' words, the picture's memory, the sound's level and
//! its way into a recording of the game.

pub mod audio;
pub mod ipc;
pub mod pace;
#[cfg(windows)]
pub mod shm;
pub mod sound;

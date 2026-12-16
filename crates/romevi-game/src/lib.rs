// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What ROME VI knows about the game: the one executable build it supports, where its functions
//! are, its script natives and how its memory is laid out. Every address here is an offset from the
//! game's image base and only holds for [`image::SUPPORTED_BLAKE3`]; `docs/GAME.md` explains them.
//!
//! Nothing here keeps multiplayer state. The client decides what to do; this crate does it in the
//! game.

pub mod callhook;
pub mod frame;
pub mod guard;
pub mod holds;
pub mod hooks;
pub mod image;
pub mod lock;
pub mod map;
pub mod memory;
pub mod natives;
pub mod player;
pub mod pools;
pub mod probe;
pub mod prompts;
pub mod repair;
pub mod script;
pub mod spawn;
pub mod story;
pub mod ui;

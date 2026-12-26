// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's script threads: finding them, the framework's own, the frame it runs in, the
//! story it ends, and what it holds.

pub mod event_table;
pub mod events;
pub mod frame;
pub mod holds;
pub mod program;
// The folder is named after its main file.
#[allow(clippy::module_inception)]
mod script;
pub mod shop_type;
pub mod story;
pub mod tick_failures;

pub use self::script::*;

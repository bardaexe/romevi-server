// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! In-game functions: what the server's resources run in this game. [`mailbox`] carries what
//! the server sends them and what they give back; [`scripts`] runs them in the Lua runtime in
//! the framework's tick; [`screen_text`] keeps their texts on the screen and draws them.

mod drivetrain;
mod effects;
pub(crate) mod mailbox;
pub(crate) mod screen_text;
pub(crate) mod scripts;

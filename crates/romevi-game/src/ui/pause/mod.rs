// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The game's own pause (Esc) menu and its Settings screen: where they are in this build, reading
//! them, and adding tabs and rows of our own made by the game's own functions
//! (`docs/design/GAME-UI.md`).
//!
//! Everything here is checked against the build once, at attach, before the first of these
//! functions is hooked or called ([`code::supported`]). One difference and nothing of this module
//! does anything.
//!
//! Which thread: the game builds and draws the menu on its UI thread, where the hooks run. A hook
//! takes no lock, allocates nothing and logs nothing: it leaves numbers in a fixed [`ring`] that
//! the framework's tick reads.

pub mod apps;
pub mod close;
pub mod code;
mod detour;
pub mod entries;
mod focus;
pub mod game_entry;
pub mod machine;
pub mod memory;
pub mod model;
pub mod open;
pub mod pages;
pub mod probe;
mod references;
pub mod ring;
pub mod rows;
pub mod texts;
pub mod tree;

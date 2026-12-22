// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bounds of a resource's game movies. The game's player shares its heaps with the game's own
//! UI, whose sizes were made for the game's own movies, so the bounds start low; the probes
//! (G1, G8) may lower them.

/// The largest movie file.
pub const MAX_FILE: usize = 1024 * 1024;
/// The most one resource's movies may weigh, all together.
pub const MAX_TOTAL: usize = 2 * 1024 * 1024;
/// The most movies one resource lists (`gfx_movies`).
pub const MAX_LISTED: usize = 8;
/// The most movies one run of an in-game function shows at once.
pub const PER_RUN: usize = 2;
/// The most movies every resource together shows in one game at once.
pub const PER_GAME: usize = 4;
/// The most calls (set, get, call) one movie takes in a frame; more wait for the next frame.
pub const CALLS_PER_FRAME: usize = 30;
/// The longest text a value carries to or from a movie, in bytes.
pub const MAX_TEXT: usize = 1024;
/// The only names a movie may import from: the game's font library and its icon movie. The game
/// resolves both itself; any other name would make the game's loader open a file by that name.
pub const IMPORTS: [&str; 2] = ["gfxfontlib.swf", "gamepad_icons.gfx"];
/// The file name endings a movie has.
pub const EXTENSIONS: [&str; 2] = [".gfx", ".swf"];
/// How deep sprites may hold sprites while the check walks them.
pub const MAX_DEPTH: usize = 8;

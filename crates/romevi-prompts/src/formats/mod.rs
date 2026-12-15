// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The two formats the icon movie is made of: the movie (GFx, the SWF format with a `GFX`
//! signature) and the ActionScript 3 bytecode of its classes (ABC).

pub mod abc;
pub mod gfx;
